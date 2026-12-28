/* Tsurugi ランタイムの Windows 版（x86_64-pc-windows-gnu。言語仕様 §15.3）。
 * runtime/tsr_rt.c と同じ関数を Win32 API で実装する。std は library/std/sys.tsr の宣言だけを通して OS を使うので、
 * ここを差し替えれば std はそのまま動く。
 *
 * Linux 版との違い：
 * - パス・引数・環境変数は UTF-8 で受け渡し、Win32 には UTF-16 にして渡す。`/` も区切りとして使え、
 *   tsr_getcwd は区切りを `/` にして返す（std のパスの扱いと揃える）
 * - パニック（tsr_abort）は終了コード 134 で終わる（Linux の SIGABRT と同じ値。Windows にはシグナルがない）
 * - 子プロセスは CreateProcessW で起こし、ジョブオブジェクトに入れる。時間切れ・強制終了はジョブごと終わらせ、
 *   終了コードは 137（Linux の SIGKILL と同じ値）。資源の上限はジョブの CPU の割合・メモリの上限・優先度で守らせる
 * - fork はない：tsr_fork_quiet は -1 を返し、プロパティテストは同じプロセスでケースを実行する
 * - futex は WaitOnAddress / WakeByAddress* で実現する */
#define WIN32_LEAN_AND_MEAN
#define __USE_MINGW_ANSI_STDIO 1
#ifndef _WIN32_WINNT
#define _WIN32_WINNT 0x0A00
#endif
#include <winsock2.h>
#include <ws2tcpip.h>
#include <windows.h>
#include <shellapi.h>
#include <synchapi.h>
#include <stdint.h>
#include <stddef.h>
#include <stdlib.h>
#include <string.h>
#include <stdio.h>

extern int32_t tsr_main(void);
extern void tsr_rt_panic(const uint8_t *msg, int64_t len, const uint8_t *loc, int64_t loclen) __attribute__((noreturn));

__attribute__((noreturn)) void tsr_alloc_failed(size_t size);

static int g_argc;
static char **g_argv;
static _Thread_local int g_panicking;
static const void *g_hook;
static SRWLOCK g_lock = SRWLOCK_INIT;

/* ---------- UTF-8 と UTF-16 ---------- */

/* UTF-8（長さ指定）を NUL 終端の UTF-16 にする（malloc 領域）。失敗なら NULL */
static wchar_t *wide(const uint8_t *s, size_t len) {
    int n = len ? MultiByteToWideChar(CP_UTF8, 0, (const char *)s, (int)len, NULL, 0) : 0;
    if (len && n <= 0) return NULL;
    wchar_t *w = malloc(((size_t)n + 1) * sizeof(wchar_t));
    if (!w) return NULL;
    if (n) MultiByteToWideChar(CP_UTF8, 0, (const char *)s, (int)len, w, n);
    w[n] = 0;
    return w;
}


/* NUL 終端の UTF-16 を UTF-8 にする（malloc 領域、NUL 終端）。out_len があれば長さを書く */
static char *narrow(const wchar_t *w, size_t *out_len) {
    int n = WideCharToMultiByte(CP_UTF8, 0, w, -1, NULL, 0, NULL, NULL);
    if (n <= 0) return NULL;
    char *s = malloc((size_t)n);
    if (!s) return NULL;
    WideCharToMultiByte(CP_UTF8, 0, w, -1, s, n, NULL, NULL);
    if (out_len) *out_len = (size_t)n - 1;
    return s;
}

/* ---------- 起動 ---------- */

/* スレッドごとの値（std.thread.LocalKey、§7.12.10）：スレッドごとにポインタ1つと、その後始末の関数を持つ。
 * 中身（値の表）は std が作る。std.thread で作ったスレッドでは std が自分で後始末し、
 * 最初のスレッドでは main が戻った後にランタイムが後始末の関数を呼ぶ（process.exit では呼ばない） */
static _Thread_local void *g_tls_ptr;
static _Thread_local void (*g_tls_dtor)(void *);
void *tsr_tls_get(void) { return g_tls_ptr; }
void tsr_tls_set(void *p, const void *dtor) { g_tls_ptr = p; g_tls_dtor = (void (*)(void *))dtor; }
static void tls_run_main_dtor(void) {
    void *p = g_tls_ptr;
    void (*d)(void *) = g_tls_dtor;
    if (p && d) d(p);
}

int main(void) {
    int n = 0;
    wchar_t **wa = CommandLineToArgvW(GetCommandLineW(), &n);
    g_argv = calloc((size_t)n + 1, sizeof(char *));
    for (int i = 0; wa && g_argv && i < n; i++) {
        g_argv[i] = narrow(wa[i], NULL);
        if (!g_argv[i]) g_argv[i] = "";
    }
    g_argc = g_argv ? n : 0;
    if (wa) LocalFree(wa);
    /* 標準出力が端末なら UTF-8 で表示させる（パイプ・ファイルにはバイトをそのまま書く） */
    SetConsoleOutputCP(CP_UTF8);
    int r = (int)tsr_main();
    tls_run_main_dtor();
    return r;
}

/* ---------- 標準入力（std.io。tsr_rt.c と同じ約束） ---------- */

static uint8_t g_in[65536];
static size_t g_in_pos, g_in_len;
static SRWLOCK g_in_lock = SRWLOCK_INIT;

int64_t tsr_stdin_read(uint8_t *buf, size_t len, int32_t line) {
    AcquireSRWLockExclusive(&g_in_lock);
    size_t done = 0;
    int err = 0;
    while (done < len) {
        if (g_in_pos == g_in_len) {
            if (done > 0 && !line) break;
            HANDLE h = GetStdHandle(STD_INPUT_HANDLE);
            DWORD got = 0;
            if (h == NULL || h == INVALID_HANDLE_VALUE) break;
            if (!ReadFile(h, g_in, (DWORD)sizeof g_in, &got, NULL)) {
                /* パイプの書き手が閉じたら終わり */
                if (GetLastError() != ERROR_BROKEN_PIPE && done == 0) err = 1;
                break;
            }
            if (got == 0) break;
            g_in_pos = 0;
            g_in_len = got;
        }
        uint8_t c = g_in[g_in_pos++];
        buf[done++] = c;
        if (line && c == '\n') break;
    }
    ReleaseSRWLockExclusive(&g_in_lock);
    return err ? -1 : (int64_t)done;
}

/* 標準入力の先読みのバッファの中身を、読み進めずに buf に写す（StdinLock の fill_buf、§13.9.1）。
   空なら OS から読み足す。終わりなら 0、誤りなら -1 */
int64_t tsr_stdin_peek(uint8_t *buf, size_t len) {
    AcquireSRWLockExclusive(&g_in_lock);
    int64_t r = 0;
    if (g_in_pos == g_in_len) {
        HANDLE h = GetStdHandle(STD_INPUT_HANDLE);
        DWORD got = 0;
        if (h == NULL || h == INVALID_HANDLE_VALUE) got = 0;
        else if (!ReadFile(h, g_in, (DWORD)sizeof g_in, &got, NULL)) {
            if (GetLastError() != ERROR_BROKEN_PIPE) r = -1;
            got = 0;
        }
        g_in_pos = 0;
        g_in_len = got;
    }
    if (r == 0) {
        size_t k = g_in_len - g_in_pos < len ? g_in_len - g_in_pos : len;
        memcpy(buf, g_in + g_in_pos, k);
        r = (int64_t)k;
    }
    ReleaseSRWLockExclusive(&g_in_lock);
    return r;
}

/* 先読みのバッファを n バイト読み進める（StdinLock の consume） */
void tsr_stdin_consume(size_t n) {
    AcquireSRWLockExclusive(&g_in_lock);
    g_in_pos = g_in_len - g_in_pos < n ? g_in_len : g_in_pos + n;
    ReleaseSRWLockExclusive(&g_in_lock);
}

/* ---------- 標準出力・パニック・終了 ---------- */

static HANDLE std_handle(int32_t fd) {
    return GetStdHandle(fd == 2 ? STD_ERROR_HANDLE : fd == 0 ? STD_INPUT_HANDLE : STD_OUTPUT_HANDLE);
}

void tsr_write(int32_t fd, const uint8_t *p, size_t len) {
    HANDLE h = std_handle(fd);
    if (h == NULL || h == INVALID_HANDLE_VALUE) return;
    while (len > 0) {
        DWORD chunk = len > 0x40000000u ? 0x40000000u : (DWORD)len, done = 0;
        if (!WriteFile(h, p, chunk, &done, NULL) || done == 0) return;
        p += done;
        len -= done;
    }
}

__attribute__((noreturn)) void tsr_abort(void) {
    fflush(stdout);
    TerminateProcess(GetCurrentProcess(), 134);
    ExitProcess(134);
}

int64_t tsr_fork_quiet(void) { return -1; }
int32_t tsr_wait_status(int64_t pid) { (void)pid; return -1; }

__attribute__((noreturn)) void tsr_exit_now(int32_t code) {
    TerminateProcess(GetCurrentProcess(), (UINT)code);
    ExitProcess((UINT)code);
}

__attribute__((noreturn)) void tsr_exit(int32_t code) { exit(code); }

_Bool tsr_begin_panic(void) {
    int was = g_panicking;
    g_panicking = 1;
    return was != 0;
}

void tsr_set_hook(const void *f) { g_hook = f; }
const void *tsr_get_hook(void) { return g_hook; }

void tsr_print_backtrace(void) {
    const char *e = getenv("TSR_BACKTRACE");
    if (!e || strcmp(e, "1") != 0) {
        static const char note[] = "note: run with `TSR_BACKTRACE=1` to display a backtrace\n";
        tsr_write(2, (const uint8_t *)note, sizeof(note) - 1);
        return;
    }
    /* 記号の表はないので、各フレームの戻り先を実行ファイルの先頭からの差で示す（addr2line -e で引ける） */
    void *frames[64];
    USHORT n = RtlCaptureStackBackTrace(0, 64, frames, NULL);
    HMODULE base = GetModuleHandleW(NULL);
    char line[96];
    static const char head[] = "stack backtrace:\n";
    tsr_write(2, (const uint8_t *)head, sizeof(head) - 1);
    for (USHORT i = 0; i < n; i++) {
        int k = snprintf(line, sizeof line, "  %2u: %p (exe+0x%llx)\n", (unsigned)i, frames[i],
                         (unsigned long long)((uintptr_t)frames[i] - (uintptr_t)base));
        tsr_write(2, (const uint8_t *)line, (size_t)k);
    }
}

/* ---------- 浮動小数点の書式（Linux 版と同じ。__USE_MINGW_ANSI_STDIO で C99 の printf を使う） ---------- */

size_t tsr_fmt_f64(double v, uint8_t *buf) {
    char tmp[64];
    if (v != v) { memcpy(buf, "NaN", 3); return 3; }
    if (v == 1.0 / 0.0) { memcpy(buf, "inf", 3); return 3; }
    if (v == -1.0 / 0.0) { memcpy(buf, "-inf", 4); return 4; }
    if (v == (double)(int64_t)v && v < 1e16 && v > -1e16) {
        int n = snprintf(tmp, sizeof tmp, "%lld", (long long)v);
        if (v == 0 && 1.0 / v < 0) n = snprintf(tmp, sizeof tmp, "-0");
        memcpy(buf, tmp, (size_t)n);
        return (size_t)n;
    }
    for (int prec = 1; prec <= 17; prec++) {
        snprintf(tmp, sizeof tmp, "%.*g", prec, v);
        if (strtod(tmp, NULL) == v) break;
    }
    size_t n = strlen(tmp);
    memcpy(buf, tmp, n);
    return n;
}

size_t tsr_fmt_f64_spec(double v, uint64_t mode, uint64_t prec, uint8_t *buf, size_t cap) {
    char small[96];
    char *out = small;
    size_t n;
    int is_f32 = (mode & 4) != 0;
    mode &= 3;
    if (prec != UINT64_MAX && prec > 65535) prec = 65535;
    if (v != v) {
        strcpy(small, "NaN");
        n = 3;
    } else if (v == 1.0 / 0.0 || v == -1.0 / 0.0) {
        strcpy(small, v > 0 ? "inf" : "-inf");
        n = strlen(small);
    } else if (mode == 0) {
        int m = snprintf(NULL, 0, "%.*f", (int)prec, v);
        out = malloc((size_t)m + 1);
        if (!out) tsr_alloc_failed((size_t)m + 1);
        snprintf(out, (size_t)m + 1, "%.*f", (int)prec, v);
        n = (size_t)m;
    } else {
        size_t sz = (prec == UINT64_MAX ? 64 : (size_t)prec + 64);
        char *m = malloc(sz);
        if (!m) tsr_alloc_failed(sz);
        if (prec == UINT64_MAX) {
            for (int p = 0; p <= 17; p++) {
                snprintf(m, sz, "%.*e", p, v);
                if (is_f32 ? (strtof(m, NULL) == (float)v) : (strtod(m, NULL) == v)) break;
            }
        } else {
            snprintf(m, sz, "%.*e", (int)prec, v);
        }
        char *e = strchr(m, 'e');
        int ex = atoi(e + 1);
        *e = 0;
        out = malloc(sz + 16);
        if (!out) tsr_alloc_failed(sz + 16);
        n = (size_t)snprintf(out, sz + 16, "%s%c%d", m, mode == 2 ? 'E' : 'e', ex);
        free(m);
    }
    memcpy(buf, out, n < cap ? n : cap);
    if (out != small) free(out);
    return n;
}

/* 浮動小数点数の解析（§13.5）。構文は呼出し側（std.str）で検査済み：[+-] 数字 [. 数字] [e[+-]数字]、または inf・infinity・nan。
 * strtod・strtof は最も近い値に丸める。s は NUL で終わらないので複写する */
static char *tsr_parse_copy(const uint8_t *s, size_t len, char *small, size_t cap) {
    char *b = len + 1 <= cap ? small : malloc(len + 1);
    if (!b) tsr_alloc_failed(len + 1);
    memcpy(b, s, len);
    b[len] = 0;
    return b;
}
double tsr_parse_f64(const uint8_t *s, size_t len) {
    char small[128];
    char *b = tsr_parse_copy(s, len, small, sizeof small);
    double v = strtod(b, NULL);
    if (b != small) free(b);
    return v;
}
float tsr_parse_f32(const uint8_t *s, size_t len) {
    char small[128];
    char *b = tsr_parse_copy(s, len, small, sizeof small);
    float v = strtof(b, NULL);
    if (b != small) free(b);
    return v;
}

/* ---------- 引数・環境変数 ---------- */

size_t tsr_argc(void) { return (size_t)g_argc; }

const uint8_t *tsr_argv(size_t i, size_t *len) {
    if ((int)i >= g_argc) { *len = 0; return NULL; }
    *len = strlen(g_argv[i]);
    return (const uint8_t *)g_argv[i];
}

/* 返した値は呼び手が解放しないので、同じ名前・値の組を覚えて使い回す（値が変われば新しく作る） */
struct env_entry { struct env_entry *next; char *name; char *value; size_t len; };
static struct env_entry *g_env;

/* i 番目の環境変数 "名前=値"（なければ NULL）。i == 0 のときに環境の写しを UTF-8 で作り直す（写しは解放しない） */
static char **g_envv;
static size_t g_envc;
const uint8_t *tsr_env_at(size_t i, size_t *out_len) {
    AcquireSRWLockExclusive(&g_lock);
    if (i == 0 || !g_envv) {
        wchar_t *cur = GetEnvironmentStringsW();
        size_t n = 0;
        for (wchar_t *p = cur; p && *p; p += wcslen(p) + 1) if (*p != L'=') n++;
        char **v = calloc(n + 1, sizeof(char *));
        size_t k = 0;
        for (wchar_t *p = cur; v && p && *p; p += wcslen(p) + 1) {
            if (*p == L'=') continue; /* "=C:=C:\..." のような隠れた項目は除く */
            size_t l = 0;
            v[k++] = narrow(p, &l);
        }
        if (cur) FreeEnvironmentStringsW(cur);
        g_envv = v;
        g_envc = v ? k : 0;
    }
    const char *r = i < g_envc ? g_envv[i] : NULL;
    ReleaseSRWLockExclusive(&g_lock);
    if (!r) return NULL;
    *out_len = strlen(r);
    return (const uint8_t *)r;
}

const uint8_t *tsr_getenv(const uint8_t *name, size_t name_len, size_t *out_len) {
    wchar_t *wn = wide(name, name_len);
    if (!wn) return NULL;
    DWORD n = GetEnvironmentVariableW(wn, NULL, 0);
    if (n == 0) { free(wn); return NULL; }
    wchar_t *wv = malloc((size_t)n * sizeof(wchar_t));
    if (!wv) { free(wn); return NULL; }
    GetEnvironmentVariableW(wn, wv, n);
    free(wn);
    size_t len = 0;
    char *v = narrow(wv, &len);
    free(wv);
    if (!v) return NULL;
    AcquireSRWLockExclusive(&g_lock);
    for (struct env_entry *e = g_env; e; e = e->next) {
        if (strlen(e->name) == name_len && memcmp(e->name, name, name_len) == 0 && e->len == len && memcmp(e->value, v, len) == 0) {
            ReleaseSRWLockExclusive(&g_lock);
            free(v);
            *out_len = len;
            return (const uint8_t *)e->value;
        }
    }
    struct env_entry *e = malloc(sizeof *e);
    char *nm = malloc(name_len + 1);
    if (!e || !nm) { ReleaseSRWLockExclusive(&g_lock); free(e); free(nm); free(v); return NULL; }
    memcpy(nm, name, name_len);
    nm[name_len] = 0;
    e->name = nm; e->value = v; e->len = len; e->next = g_env;
    g_env = e;
    ReleaseSRWLockExclusive(&g_lock);
    *out_len = len;
    return (const uint8_t *)v;
}

/* ---------- ファイル ---------- */

static HANDLE open_path(const uint8_t *path, size_t path_len, DWORD access, DWORD disp) {
    wchar_t *w = wide(path, path_len);
    if (!w) return INVALID_HANDLE_VALUE;
    HANDLE h = CreateFileW(w, access, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL, disp,
                           FILE_ATTRIBUTE_NORMAL | FILE_FLAG_BACKUP_SEMANTICS, NULL);
    free(w);
    return h;
}

static int write_all(HANDLE h, const uint8_t *data, size_t len) {
    while (len > 0) {
        DWORD chunk = len > 0x40000000u ? 0x40000000u : (DWORD)len, done = 0;
        if (!WriteFile(h, data, chunk, &done, NULL) || done == 0) return -1;
        data += done;
        len -= done;
    }
    return 0;
}

uint8_t *tsr_read_file(const uint8_t *path, size_t path_len, size_t *out_len) {
    HANDLE h = open_path(path, path_len, GENERIC_READ, OPEN_EXISTING);
    if (h == INVALID_HANDLE_VALUE) return NULL;
    LARGE_INTEGER sz;
    if (!GetFileSizeEx(h, &sz)) { CloseHandle(h); return NULL; }
    size_t cap = (size_t)sz.QuadPart + 1, len = 0;
    uint8_t *buf = malloc(cap);
    if (!buf) { CloseHandle(h); return NULL; }
    for (;;) {
        if (len == cap) {
            cap *= 2;
            uint8_t *nb = realloc(buf, cap);
            if (!nb) { free(buf); CloseHandle(h); return NULL; }
            buf = nb;
        }
        DWORD want = cap - len > 0x40000000u ? 0x40000000u : (DWORD)(cap - len), got = 0;
        if (!ReadFile(h, buf + len, want, &got, NULL)) { free(buf); CloseHandle(h); return NULL; }
        if (got == 0) break;
        len += got;
    }
    CloseHandle(h);
    *out_len = len;
    return buf;
}

int32_t tsr_write_file(const uint8_t *path, size_t path_len, const uint8_t *data, size_t len) {
    HANDLE h = open_path(path, path_len, GENERIC_WRITE, CREATE_ALWAYS);
    if (h == INVALID_HANDLE_VALUE) return -1;
    int r = write_all(h, data, len);
    CloseHandle(h);
    return r;
}

/* Windows では利用者のプロファイルの下のファイルは既定で本人（と管理者）だけが読める。ACL は変えない */
int32_t tsr_write_file_private(const uint8_t *path, size_t path_len, const uint8_t *data, size_t len) {
    return tsr_write_file(path, path_len, data, len);
}

/* 0=なし、1=ファイル、2=ディレクトリ */
int32_t tsr_path_kind(const uint8_t *path, size_t path_len) {
    wchar_t *w = wide(path, path_len);
    if (!w) return 0;
    DWORD a = GetFileAttributesW(w);
    free(w);
    if (a == INVALID_FILE_ATTRIBUTES) return 0;
    return (a & FILE_ATTRIBUTE_DIRECTORY) ? 2 : 1;
}

/* メタデータ（§13.9.1）：out[0]=種類（1 ファイル・2 ディレクトリ・3 リンク（再解析点）・4 その他）、out[1]=大きさ、
 * out[2]=更新時刻（UNIX 時刻のナノ秒）、out[3]=読み取り専用なら 1。follow が 0 なら再解析点をたどらない */
int32_t tsr_path_meta(const uint8_t *path, size_t path_len, int32_t follow, uint64_t *out) {
    wchar_t *w = wide(path, path_len);
    if (!w) return -1;
    WIN32_FILE_ATTRIBUTE_DATA d;
    BOOL ok = GetFileAttributesExW(w, GetFileExInfoStandard, &d);
    if (ok && follow && (d.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT)) {
        /* リンクの先を開いて調べる */
        HANDLE h = CreateFileW(w, 0, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL);
        BY_HANDLE_FILE_INFORMATION bi;
        ok = h != INVALID_HANDLE_VALUE && GetFileInformationByHandle(h, &bi);
        if (h != INVALID_HANDLE_VALUE) CloseHandle(h);
        if (ok) {
            d.dwFileAttributes = bi.dwFileAttributes;
            d.ftLastWriteTime = bi.ftLastWriteTime;
            d.nFileSizeHigh = bi.nFileSizeHigh;
            d.nFileSizeLow = bi.nFileSizeLow;
        }
    }
    free(w);
    if (!ok) return -1;
    DWORD a = d.dwFileAttributes;
    out[0] = (!follow && (a & FILE_ATTRIBUTE_REPARSE_POINT)) ? 3 : (a & FILE_ATTRIBUTE_DIRECTORY) ? 2 : 1;
    out[1] = (a & FILE_ATTRIBUTE_DIRECTORY) ? 0 : (((uint64_t)d.nFileSizeHigh << 32) | d.nFileSizeLow);
    /* FILETIME は 1601 年からの 100 ナノ秒単位 */
    uint64_t t = ((uint64_t)d.ftLastWriteTime.dwHighDateTime << 32) | d.ftLastWriteTime.dwLowDateTime;
    const uint64_t epoch = 116444736000000000ULL;
    out[2] = t > epoch ? (t - epoch) * 100 : 0;
    out[3] = (a & FILE_ATTRIBUTE_READONLY) != 0;
    /* 許可の bit は属性から作る：読み取り専用なら 0444、そうでなければ 0666（ディレクトリは実行の bit も立てる） */
    out[4] = (out[3] ? 0444 : 0666) | ((a & FILE_ATTRIBUTE_DIRECTORY) ? 0111 : 0);
    return 0;
}

/* シンボリックリンク（is_dir ならディレクトリへのリンク）。開発者モードでなければ管理者の権限が要る */
int32_t tsr_symlink(const uint8_t *orig, size_t orig_len, const uint8_t *lnk, size_t lnk_len, int32_t is_dir) {
    wchar_t *a = wide(orig, orig_len), *b = wide(lnk, lnk_len);
    for (wchar_t *q = a; q && *q; q++) if (*q == L'/') *q = L'\\';
    DWORD fl = (is_dir ? SYMBOLIC_LINK_FLAG_DIRECTORY : 0) | 0x2 /* SYMBOLIC_LINK_FLAG_ALLOW_UNPRIVILEGED_CREATE */;
    BOOL ok = a && b && CreateSymbolicLinkW(b, a, fl);
    free(a);
    free(b);
    return ok ? 0 : -1;
}

int32_t tsr_hard_link(const uint8_t *orig, size_t orig_len, const uint8_t *lnk, size_t lnk_len) {
    wchar_t *a = wide(orig, orig_len), *b = wide(lnk, lnk_len);
    BOOL ok = a && b && CreateHardLinkW(b, a, NULL);
    free(a);
    free(b);
    return ok ? 0 : -1;
}

/* 再解析点の中身の解読は v0.1 では行わない（ERROR_NOT_SUPPORTED） */
uint8_t *tsr_read_link(const uint8_t *path, size_t path_len, size_t *out_len) {
    (void)path;
    (void)path_len;
    (void)out_len;
    SetLastError(ERROR_NOT_SUPPORTED);
    return NULL;
}

/* 書込みの bit がどれも立っていなければ読み取り専用の属性を立て、そうでなければ外す */
int32_t tsr_set_mode(const uint8_t *path, size_t path_len, uint32_t mode) {
    wchar_t *w = wide(path, path_len);
    if (!w) return -1;
    DWORD a = GetFileAttributesW(w);
    BOOL ok = a != INVALID_FILE_ATTRIBUTES;
    if (ok) {
        DWORD na = (mode & 0222) ? (a & ~(DWORD)FILE_ATTRIBUTE_READONLY) : (a | FILE_ATTRIBUTE_READONLY);
        if (na == 0) na = FILE_ATTRIBUTE_NORMAL;
        ok = na == a || SetFileAttributesW(w, na);
    }
    free(w);
    return ok ? 0 : -1;
}

int32_t tsr_create_dir(const uint8_t *path, size_t path_len) {
    wchar_t *w = wide(path, path_len);
    if (!w) return -1;
    BOOL ok = CreateDirectoryW(w, NULL);
    free(w);
    return ok ? 0 : -1;
}

/* 空のディレクトリだけを消す */
int32_t tsr_remove_dir(const uint8_t *path, size_t path_len) {
    wchar_t *w = wide(path, path_len);
    if (!w) return -1;
    BOOL ok = RemoveDirectoryW(w);
    free(w);
    return ok ? 0 : -1;
}

/* 内容と属性を写す。写したバイト数（失敗なら -1） */
int64_t tsr_copy_file(const uint8_t *from, size_t from_len, const uint8_t *to, size_t to_len) {
    wchar_t *a = wide(from, from_len), *b = wide(to, to_len);
    if (!a || !b) { free(a); free(b); return -1; }
    BOOL ok = CopyFileW(a, b, FALSE);
    int64_t n = -1;
    if (ok) {
        WIN32_FILE_ATTRIBUTE_DATA d;
        if (GetFileAttributesExW(b, GetFileExInfoStandard, &d)) n = (int64_t)(((uint64_t)d.nFileSizeHigh << 32) | d.nFileSizeLow);
    }
    free(a); free(b);
    return n;
}

int32_t tsr_chdir(const uint8_t *path, size_t path_len) {
    wchar_t *w = wide(path, path_len);
    if (!w) return -1;
    BOOL ok = SetCurrentDirectoryW(w);
    free(w);
    return ok ? 0 : -1;
}

/* 環境変数の設定・削除（std.env.set_var・remove_var は unsafe：他のスレッドが同時に読み書きしないこと） */
int32_t tsr_setenv(const uint8_t *name, size_t name_len, const uint8_t *val, size_t val_len) {
    wchar_t *k = wide(name, name_len), *v = wide(val, val_len);
    BOOL ok = k && v && SetEnvironmentVariableW(k, v);
    free(k); free(v);
    return ok ? 0 : -1;
}

int32_t tsr_unsetenv(const uint8_t *name, size_t name_len) {
    wchar_t *k = wide(name, name_len);
    BOOL ok = k && (SetEnvironmentVariableW(k, NULL) || GetLastError() == ERROR_ENVVAR_NOT_FOUND);
    free(k);
    return ok ? 0 : -1;
}

static int is_sep(wchar_t c) { return c == L'/' || c == L'\\'; }

int32_t tsr_create_dir_all(const uint8_t *path, size_t path_len) {
    wchar_t *w = wide(path, path_len);
    if (!w) return -1;
    size_t n = wcslen(w);
    /* ドライブ（C:）と UNC（\\server\share）の部分は作らない */
    size_t start = 1;
    if (n >= 2 && w[1] == L':') start = 3;
    for (size_t i = start; i <= n; i++) {
        if (i == n || is_sep(w[i])) {
            wchar_t c = w[i];
            w[i] = 0;
            if (w[0] && !(i == 2 && w[1] == L':')) {
                DWORD a = GetFileAttributesW(w);
                if (a == INVALID_FILE_ATTRIBUTES && !CreateDirectoryW(w, NULL) && GetLastError() != ERROR_ALREADY_EXISTS) {
                    free(w);
                    return -1;
                }
            }
            w[i] = c;
        }
    }
    free(w);
    return 0;
}

int32_t tsr_remove_file(const uint8_t *path, size_t path_len) {
    wchar_t *w = wide(path, path_len);
    if (!w) return -1;
    BOOL ok = DeleteFileW(w);
    if (!ok && GetLastError() == ERROR_ACCESS_DENIED) {
        /* 読み取り専用の属性があれば外して消す（Linux の unlink と同じく、ディレクトリの書込み権だけで消せる扱い） */
        DWORD a = GetFileAttributesW(w);
        if (a != INVALID_FILE_ATTRIBUTES && (a & FILE_ATTRIBUTE_READONLY) && !(a & FILE_ATTRIBUTE_DIRECTORY)) {
            SetFileAttributesW(w, a & ~FILE_ATTRIBUTE_READONLY);
            ok = DeleteFileW(w);
        }
    }
    free(w);
    return ok ? 0 : -1;
}

int32_t tsr_rename_file(const uint8_t *from, size_t from_len, const uint8_t *to, size_t to_len) {
    wchar_t *a = wide(from, from_len), *b = wide(to, to_len);
    BOOL ok = a && b && MoveFileExW(a, b, MOVEFILE_REPLACE_EXISTING | MOVEFILE_COPY_ALLOWED);
    free(a);
    free(b);
    return ok ? 0 : -1;
}

/* ファイルの表：Linux の fd と同じく小さな整数で HANDLE を指す（3 から） */
#define TSR_FILE_MAX 1024
static HANDLE g_files[TSR_FILE_MAX];

static HANDLE file_of(int32_t fd) {
    if (fd < 3 || fd >= TSR_FILE_MAX) return INVALID_HANDLE_VALUE;
    HANDLE h = g_files[fd];
    return h ? h : INVALID_HANDLE_VALUE;
}

/* mode 0=読込み、1=読み書き（なければ作る） */
int32_t tsr_file_open(const uint8_t *path, size_t path_len, int32_t mode) {
    HANDLE h = mode == 0 ? open_path(path, path_len, GENERIC_READ, OPEN_EXISTING)
             : mode == 2 ? open_path(path, path_len, GENERIC_READ | GENERIC_WRITE, CREATE_ALWAYS)
                         : open_path(path, path_len, GENERIC_READ | GENERIC_WRITE, OPEN_ALWAYS);
    if (h == INVALID_HANDLE_VALUE) return -1;
    AcquireSRWLockExclusive(&g_lock);
    for (int i = 3; i < TSR_FILE_MAX; i++) {
        if (!g_files[i]) {
            g_files[i] = h;
            ReleaseSRWLockExclusive(&g_lock);
            return i;
        }
    }
    ReleaseSRWLockExclusive(&g_lock);
    CloseHandle(h);
    return -1;
}

/* OpenOptions で開く（§13.9.4）。flags：1 読込み、2 書込み、4 なければ作る、8 必ず新しく作る、16 空にする */
int32_t tsr_file_open_ex(const uint8_t *path, size_t path_len, int32_t flags) {
    DWORD access = ((flags & 1) ? GENERIC_READ : 0) | ((flags & 2) ? GENERIC_WRITE : 0);
    DWORD disp = (flags & 8) ? CREATE_NEW
               : (flags & 4) ? ((flags & 16) ? CREATE_ALWAYS : OPEN_ALWAYS)
               : (flags & 16) ? TRUNCATE_EXISTING : OPEN_EXISTING;
    HANDLE h = open_path(path, path_len, access, disp);
    if (h == INVALID_HANDLE_VALUE) return -1;
    AcquireSRWLockExclusive(&g_lock);
    for (int i = 3; i < TSR_FILE_MAX; i++) {
        if (!g_files[i]) {
            g_files[i] = h;
            ReleaseSRWLockExclusive(&g_lock);
            return i;
        }
    }
    ReleaseSRWLockExclusive(&g_lock);
    CloseHandle(h);
    SetLastError(ERROR_TOO_MANY_OPEN_FILES);
    return -1;
}

/* 正規の絶対パス（§13.9.4）。`\\?\` を外し、区切りを `/` にする（tsr_getcwd と揃える）。なければ NULL */
uint8_t *tsr_realpath(const uint8_t *path, size_t path_len, size_t *out_len) {
    HANDLE h = open_path(path, path_len, 0, OPEN_EXISTING);
    if (h == INVALID_HANDLE_VALUE) return NULL;
    DWORD n = GetFinalPathNameByHandleW(h, NULL, 0, FILE_NAME_NORMALIZED | VOLUME_NAME_DOS);
    wchar_t *w = n ? malloc(((size_t)n + 1) * sizeof(wchar_t)) : NULL;
    if (!w || GetFinalPathNameByHandleW(h, w, n + 1, FILE_NAME_NORMALIZED | VOLUME_NAME_DOS) == 0) {
        DWORD e = GetLastError();
        free(w);
        CloseHandle(h);
        SetLastError(e);
        return NULL;
    }
    CloseHandle(h);
    wchar_t *s = w;
    if (wcsncmp(s, L"\\\\?\\UNC\\", 8) == 0) { s += 6; s[0] = L'\\'; }
    else if (wcsncmp(s, L"\\\\?\\", 4) == 0) s += 4;
    for (wchar_t *q = s; *q; q++) if (*q == L'\\') *q = L'/';
    char *r = narrow(s, out_len);
    free(w);
    return (uint8_t *)r;
}

int64_t tsr_file_read_at(int32_t fd, uint8_t *buf, size_t len, uint64_t off) {
    HANDLE h = file_of(fd);
    if (h == INVALID_HANDLE_VALUE) return -1;
    size_t done = 0;
    while (done < len) {
        OVERLAPPED o;
        memset(&o, 0, sizeof o);
        uint64_t at = off + done;
        o.Offset = (DWORD)at;
        o.OffsetHigh = (DWORD)(at >> 32);
        DWORD want = len - done > 0x40000000u ? 0x40000000u : (DWORD)(len - done), got = 0;
        if (!ReadFile(h, buf + done, want, &got, &o)) {
            if (GetLastError() == ERROR_HANDLE_EOF) break;
            return -1;
        }
        if (got == 0) break;
        done += got;
    }
    return (int64_t)done;
}

int64_t tsr_file_write_at(int32_t fd, const uint8_t *buf, size_t len, uint64_t off) {
    HANDLE h = file_of(fd);
    if (h == INVALID_HANDLE_VALUE) return -1;
    size_t done = 0;
    while (done < len) {
        OVERLAPPED o;
        memset(&o, 0, sizeof o);
        uint64_t at = off + done;
        o.Offset = (DWORD)at;
        o.OffsetHigh = (DWORD)(at >> 32);
        DWORD want = len - done > 0x40000000u ? 0x40000000u : (DWORD)(len - done), put = 0;
        if (!WriteFile(h, buf + done, want, &put, &o) || put == 0) return -1;
        done += put;
    }
    return (int64_t)done;
}

/* 長さを変える（File.set_len、§13.9.4） */
int32_t tsr_file_set_len(int32_t fd, uint64_t size) {
    HANDLE h = file_of(fd);
    if (h == INVALID_HANDLE_VALUE) { SetLastError(ERROR_INVALID_HANDLE); return -1; }
    FILE_END_OF_FILE_INFO info;
    info.EndOfFile.QuadPart = (LONGLONG)size;
    return SetFileInformationByHandle(h, FileEndOfFileInfo, &info, sizeof info) ? 0 : -1;
}

int64_t tsr_file_len(int32_t fd) {
    LARGE_INTEGER sz;
    HANDLE h = file_of(fd);
    if (h == INVALID_HANDLE_VALUE || !GetFileSizeEx(h, &sz)) return -1;
    return (int64_t)sz.QuadPart;
}

int32_t tsr_file_sync(int32_t fd) {
    HANDLE h = file_of(fd);
    return h != INVALID_HANDLE_VALUE && FlushFileBuffers(h) ? 0 : -1;
}

int32_t tsr_file_close(int32_t fd) {
    HANDLE h = file_of(fd);
    if (h == INVALID_HANDLE_VALUE) return -1;
    AcquireSRWLockExclusive(&g_lock);
    g_files[fd] = NULL;
    ReleaseSRWLockExclusive(&g_lock);
    return CloseHandle(h) ? 0 : -1;
}

/* ---------- ディレクトリ ---------- */

static wchar_t *join_wild(const wchar_t *dir, const wchar_t *name) {
    size_t a = wcslen(dir), b = wcslen(name);
    wchar_t *w = malloc((a + b + 2) * sizeof(wchar_t));
    if (!w) return NULL;
    memcpy(w, dir, a * sizeof(wchar_t));
    size_t k = a;
    if (k > 0 && !is_sep(w[k - 1])) w[k++] = L'\\';
    memcpy(w + k, name, (b + 1) * sizeof(wchar_t));
    return w;
}

static int is_dot(const wchar_t *n) { return (n[0] == L'.' && n[1] == 0) || (n[0] == L'.' && n[1] == L'.' && n[2] == 0); }

/* 各項目は「種別（'d' / 'f'）＋名前（UTF-8）＋\0」を連ねた malloc 領域。"." と ".." は含めない */
uint8_t *tsr_read_dir(const uint8_t *path, size_t path_len, size_t *out_len) {
    wchar_t *dir = wide(path, path_len);
    if (!dir) return NULL;
    DWORD a = GetFileAttributesW(dir);
    if (a == INVALID_FILE_ATTRIBUTES || !(a & FILE_ATTRIBUTE_DIRECTORY)) { free(dir); return NULL; }
    wchar_t *pat = join_wild(dir, L"*");
    free(dir);
    if (!pat) return NULL;
    WIN32_FIND_DATAW fd;
    HANDLE f = FindFirstFileW(pat, &fd);
    free(pat);
    size_t cap = 256, len = 0;
    uint8_t *buf = malloc(cap);
    if (!buf) { if (f != INVALID_HANDLE_VALUE) FindClose(f); return NULL; }
    if (f == INVALID_HANDLE_VALUE) { *out_len = 0; return buf; }
    do {
        if (is_dot(fd.cFileName)) continue;
        size_t n = 0;
        char *name = narrow(fd.cFileName, &n);
        if (!name) continue;
        while (len + n + 2 > cap) {
            cap *= 2;
            uint8_t *nb = realloc(buf, cap);
            if (!nb) { free(name); free(buf); FindClose(f); return NULL; }
            buf = nb;
        }
        buf[len++] = (fd.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) ? 'd' : 'f';
        memcpy(buf + len, name, n);
        len += n;
        buf[len++] = 0;
        free(name);
    } while (FindNextFileW(f, &fd));
    FindClose(f);
    *out_len = len;
    return buf;
}

/* 中身ごと消す。リンク（再解析点）はたどらずにリンクだけを消す */
static int remove_tree(const wchar_t *p) {
    DWORD a = GetFileAttributesW(p);
    if (a == INVALID_FILE_ATTRIBUTES) {
        DWORD e = GetLastError();
        return (e == ERROR_FILE_NOT_FOUND || e == ERROR_PATH_NOT_FOUND) ? 0 : -1;
    }
    if (a & FILE_ATTRIBUTE_READONLY) SetFileAttributesW(p, a & ~FILE_ATTRIBUTE_READONLY);
    if (!(a & FILE_ATTRIBUTE_DIRECTORY)) return DeleteFileW(p) ? 0 : -1;
    if (a & FILE_ATTRIBUTE_REPARSE_POINT) return RemoveDirectoryW(p) ? 0 : -1;
    int rc = 0;
    wchar_t *pat = join_wild(p, L"*");
    if (!pat) return -1;
    WIN32_FIND_DATAW fd;
    HANDLE f = FindFirstFileW(pat, &fd);
    free(pat);
    if (f != INVALID_HANDLE_VALUE) {
        do {
            if (is_dot(fd.cFileName)) continue;
            wchar_t *full = join_wild(p, fd.cFileName);
            if (!full || remove_tree(full) != 0) rc = -1;
            free(full);
        } while (FindNextFileW(f, &fd));
        FindClose(f);
    }
    if (!RemoveDirectoryW(p)) rc = -1;
    return rc;
}

int32_t tsr_remove_dir_all(const uint8_t *path, size_t path_len) {
    wchar_t *w = wide(path, path_len);
    if (!w) return -1;
    int r = remove_tree(w);
    free(w);
    return r;
}

/* 現在の作業ディレクトリ（malloc 領域、区切りは `/`） */
/* 直前に失敗した OS の呼出しの誤り（§13.9.1）：(GetLastError() << 8) | 種類。種類は std.io の対応表と同じ番号 */
int64_t tsr_last_os_error(void) {
    DWORD e = GetLastError();
    int k;
    switch (e) {
    case ERROR_FILE_NOT_FOUND: case ERROR_PATH_NOT_FOUND: case ERROR_INVALID_DRIVE: k = 11; break;
    case ERROR_ACCESS_DENIED: case ERROR_SHARING_VIOLATION: case ERROR_WRITE_PROTECT: k = 13; break;
    case ERROR_FILE_EXISTS: case ERROR_ALREADY_EXISTS: k = 14; break;
    case ERROR_DIRECTORY: k = 16; break;
    case ERROR_DIR_NOT_EMPTY: k = 17; break;
    case ERROR_INVALID_NAME: case ERROR_INVALID_PARAMETER: case ERROR_FILENAME_EXCED_RANGE: k = 10; break;
    case ERROR_BROKEN_PIPE: case ERROR_NO_DATA: k = 9; break;
    default: k = 1; break;
    }
    return ((int64_t)(uint32_t)e << 8) | k;
}

uint8_t *tsr_getcwd(size_t *out_len) {
    DWORD n = GetCurrentDirectoryW(0, NULL);
    if (n == 0) return NULL;
    wchar_t *w = malloc((size_t)n * sizeof(wchar_t));
    if (!w) return NULL;
    GetCurrentDirectoryW(n, w);
    for (wchar_t *q = w; *q; q++) if (*q == L'\\') *q = L'/';
    char *s = narrow(w, out_len);
    free(w);
    return (uint8_t *)s;
}

/* ---------- 時刻 ---------- */

uint64_t tsr_clock_realtime_ns(void) {
    FILETIME ft;
    GetSystemTimePreciseAsFileTime(&ft);
    uint64_t t = ((uint64_t)ft.dwHighDateTime << 32) | ft.dwLowDateTime;
    /* 1601-01-01 からの 100 ns 単位を、1970-01-01 からの ns にする */
    return (t - 116444736000000000ull) * 100ull;
}

uint64_t tsr_clock_ns(void) {
    static LARGE_INTEGER freq;
    LARGE_INTEGER c;
    if (freq.QuadPart == 0) QueryPerformanceFrequency(&freq);
    QueryPerformanceCounter(&c);
    uint64_t f = (uint64_t)freq.QuadPart, v = (uint64_t)c.QuadPart;
    return (v / f) * 1000000000ull + (v % f) * 1000000000ull / f;
}

static uint64_t mono_ms(void) { return tsr_clock_ns() / 1000000ull; }

__attribute__((noreturn)) void tsr_alloc_failed(size_t size) {
    char buf[96];
    int n = snprintf(buf, sizeof buf, "memory allocation of %zu bytes failed\n", size);
    tsr_write(2, (const uint8_t *)buf, (size_t)n);
    tsr_abort();
}

/* ---------- 子プロセス ---------- */

/* MSVC の規則で 1 つの引数を引用する（CommandLineToArgvW が元に戻せる形） */
static void quote_arg(wchar_t **buf, size_t *len, size_t *cap, const wchar_t *a) {
    size_t need = wcslen(a) * 2 + 4;
    while (*len + need >= *cap) {
        *cap = *cap ? *cap * 2 : 256;
        *buf = realloc(*buf, *cap * sizeof(wchar_t));
        if (!*buf) tsr_alloc_failed(*cap * sizeof(wchar_t));
    }
    wchar_t *o = *buf + *len;
    if (*len > 0) *o++ = L' ';
    int plain = a[0] != 0 && wcspbrk(a, L" \t\n\v\"") == NULL;
    if (plain) {
        size_t n = wcslen(a);
        memcpy(o, a, n * sizeof(wchar_t));
        o += n;
    } else {
        *o++ = L'"';
        for (const wchar_t *p = a;; p++) {
            size_t bs = 0;
            while (*p == L'\\') { p++; bs++; }
            if (*p == 0) { for (size_t i = 0; i < bs * 2; i++) *o++ = L'\\'; break; }
            if (*p == L'"') { for (size_t i = 0; i < bs * 2 + 1; i++) *o++ = L'\\'; *o++ = L'"'; }
            else { for (size_t i = 0; i < bs; i++) *o++ = L'\\'; *o++ = *p; }
        }
        *o++ = L'"';
    }
    *o = 0;
    *len = (size_t)(o - *buf);
}

/* 「\0 で終わる文字列」を argc 個連ねた argv から、コマンド行を作る */
static wchar_t *command_line(const uint8_t *argv_buf, size_t argv_len, size_t argc) {
    wchar_t *buf = NULL;
    size_t len = 0, cap = 0, off = 0;
    for (size_t i = 0; i < argc && off <= argv_len; i++) {
        size_t n = strnlen((const char *)argv_buf + off, argv_len - off);
        wchar_t *w = wide(argv_buf + off, n);
        if (!w) { free(buf); return NULL; }
        quote_arg(&buf, &len, &cap, w);
        free(w);
        off += n + 1;
    }
    return buf;
}

/* 今の環境に "K=V" を argc 個（envc）追加・上書きした環境ブロック（UTF-16、二重の NUL で終わる） */
static wchar_t *env_block(const uint8_t *env_buf, size_t env_len, size_t envc) {
    if (envc == 0) return NULL;
    wchar_t **adds = calloc(envc, sizeof(wchar_t *));
    if (!adds) return NULL;
    size_t off = 0;
    for (size_t i = 0; i < envc && off <= env_len; i++) {
        size_t n = strnlen((const char *)env_buf + off, env_len - off);
        adds[i] = wide(env_buf + off, n);
        off += n + 1;
    }
    wchar_t *cur = GetEnvironmentStringsW();
    size_t cap = 1024, len = 0;
    wchar_t *out = malloc(cap * sizeof(wchar_t));
    #define PUSH(s) do { size_t _n = wcslen(s) + 1; while (len + _n + 1 > cap) { cap *= 2; out = realloc(out, cap * sizeof(wchar_t)); if (!out) tsr_alloc_failed(cap); } memcpy(out + len, s, _n * sizeof(wchar_t)); len += _n; } while (0)
    for (wchar_t *p = cur; p && *p; p += wcslen(p) + 1) {
        const wchar_t *eq = wcschr(p + 1, L'=');
        size_t kl = eq ? (size_t)(eq - p) : wcslen(p);
        int replaced = 0;
        for (size_t i = 0; i < envc; i++) {
            const wchar_t *ae = adds[i] ? wcschr(adds[i], L'=') : NULL;
            if (ae && (size_t)(ae - adds[i]) == kl && _wcsnicmp(adds[i], p, kl) == 0) { replaced = 1; break; }
        }
        if (!replaced) PUSH(p);
    }
    for (size_t i = 0; i < envc; i++) if (adds[i]) { PUSH(adds[i]); free(adds[i]); }
    #undef PUSH
    out[len] = 0;
    if (cur) FreeEnvironmentStringsW(cur);
    free(adds);
    return out;
}

/* ---- 子プロセスの資源の上限（std.process.Limits）：次に起こす子のジョブに付ける ---- */
struct tsr_limits { uint32_t cpu_pct; uint64_t mem_mib; uint64_t net_kbps; int32_t low; };
static struct tsr_limits tsr_pending_limits;

void tsr_proc_limits(uint32_t cpu_pct, uint64_t mem_mib, uint64_t net_kbps, int32_t low) {
    tsr_pending_limits.cpu_pct = cpu_pct;
    tsr_pending_limits.mem_mib = mem_mib;
    tsr_pending_limits.net_kbps = net_kbps;
    tsr_pending_limits.low = low;
}

static struct tsr_limits take_limits(void) {
    struct tsr_limits l = tsr_pending_limits;
    memset(&tsr_pending_limits, 0, sizeof tsr_pending_limits);
    return l;
}

/* ジョブ：閉じると中のプロセスがすべて終わる。上限は守らせられなければ（古い Windows・wine）黙って外す */
static HANDLE make_job(const struct tsr_limits *l) {
    HANDLE job = CreateJobObjectW(NULL, NULL);
    if (!job) return NULL;
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION x;
    memset(&x, 0, sizeof x);
    x.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    if (l->mem_mib > 0) {
        x.BasicLimitInformation.LimitFlags |= JOB_OBJECT_LIMIT_JOB_MEMORY;
        x.JobMemoryLimit = (SIZE_T)(l->mem_mib << 20);
    }
    if (l->low) {
        x.BasicLimitInformation.LimitFlags |= JOB_OBJECT_LIMIT_PRIORITY_CLASS;
        x.BasicLimitInformation.PriorityClass = BELOW_NORMAL_PRIORITY_CLASS;
    }
    if (!SetInformationJobObject(job, JobObjectExtendedLimitInformation, &x, sizeof x)) {
        x.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(job, JobObjectExtendedLimitInformation, &x, sizeof x);
    }
    if (l->cpu_pct > 0 && l->cpu_pct < 100) {
        JOBOBJECT_CPU_RATE_CONTROL_INFORMATION c;
        memset(&c, 0, sizeof c);
        c.ControlFlags = JOB_OBJECT_CPU_RATE_CONTROL_ENABLE | JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP;
        c.CpuRate = l->cpu_pct * 100; /* 1 万分率 */
        SetInformationJobObject(job, JobObjectCpuRateControlInformation, &c, sizeof c);
    }
    return job;
}

struct tsr_proc {
    int used;
    HANDLE proc, job;
    DWORD pid;
    HANDLE in_w, out_r, err_r;
    HANDLE in_thread;
    uint8_t *ob, *eb; size_t ol, oc, el, ec;
    uint64_t start_ms, timeout_ms;
    int timed_out;
    int failed;   /* 起動できなかった（見つからないプログラムなど）。Linux 版と同じく終了コード 127 で終わったことにする */
};

#define TSR_PROC_MAX 64
#define TSR_PROC_OUT_MAX (64u * 1024u * 1024u)
static struct tsr_proc tsr_procs[TSR_PROC_MAX];

static int append_buf(uint8_t **buf, size_t *len, size_t *cap, const uint8_t *src, size_t n) {
    while (*len + n > *cap) {
        size_t nc = *cap ? *cap * 2 : 4096;
        uint8_t *nb = realloc(*buf, nc);
        if (!nb) return -1;
        *buf = nb;
        *cap = nc;
    }
    memcpy(*buf + *len, src, n);
    *len += n;
    return 0;
}

/* 標準入力に渡すデータを別のスレッドで書いて閉じる（無名パイプは待たない書込みができないため） */
struct feeder { HANDLE h; uint8_t *data; size_t len; };
static DWORD WINAPI feed_input(LPVOID p) {
    struct feeder *f = p;
    write_all(f->h, f->data, f->len);
    CloseHandle(f->h);
    free(f->data);
    free(f);
    return 0;
}

/* 起こした子の状態を p に入れる。戻り値 0=起動した、-1=起動できなかった */
static int start_child(struct tsr_proc *p, const uint8_t *argv_buf, size_t argv_len, size_t argc,
                       const uint8_t *cwd, size_t cwd_len, const uint8_t *env_buf, size_t env_len, size_t envc,
                       const uint8_t *in, size_t in_len, uint64_t timeout_ms) {
    struct tsr_limits lim = take_limits();
    if (argc == 0) return -1;
    wchar_t *cmd = command_line(argv_buf, argv_len, argc);
    int cmd_ok = cmd != NULL;
    wchar_t *env = env_block(env_buf, env_len, envc);
    wchar_t *dir = cwd_len ? wide(cwd, cwd_len) : NULL;
    SECURITY_ATTRIBUTES sa = { sizeof sa, NULL, TRUE };
    HANDLE in_r = NULL, in_w = NULL, out_r = NULL, out_w = NULL, err_r = NULL, err_w = NULL;
    int ok = cmd && CreatePipe(&in_r, &in_w, &sa, 0) && CreatePipe(&out_r, &out_w, &sa, 0) && CreatePipe(&err_r, &err_w, &sa, 0);
    if (ok) {
        /* 親の側の端は子に受け継がせない */
        SetHandleInformation(in_w, HANDLE_FLAG_INHERIT, 0);
        SetHandleInformation(out_r, HANDLE_FLAG_INHERIT, 0);
        SetHandleInformation(err_r, HANDLE_FLAG_INHERIT, 0);
    }
    STARTUPINFOW si;
    PROCESS_INFORMATION pi;
    memset(&si, 0, sizeof si);
    memset(&pi, 0, sizeof pi);
    si.cb = sizeof si;
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdInput = in_r;
    si.hStdOutput = out_w;
    si.hStdError = err_w;
    HANDLE job = ok ? make_job(&lim) : NULL;
    if (ok) {
        ok = CreateProcessW(NULL, cmd, NULL, NULL, TRUE, CREATE_UNICODE_ENVIRONMENT | CREATE_SUSPENDED | CREATE_NO_WINDOW,
                            env, dir, &si, &pi);
    }
    free(cmd);
    free(env);
    free(dir);
    if (in_r) CloseHandle(in_r);
    if (out_w) CloseHandle(out_w);
    if (err_w) CloseHandle(err_w);
    if (!ok) {
        if (in_w) CloseHandle(in_w);
        if (out_r) CloseHandle(out_r);
        if (err_r) CloseHandle(err_r);
        if (job) CloseHandle(job);
        return cmd_ok ? -2 : -1;
    }
    if (job) AssignProcessToJobObject(job, pi.hProcess);
    ResumeThread(pi.hThread);
    CloseHandle(pi.hThread);
    memset(p, 0, sizeof *p);
    p->used = 1;
    p->proc = pi.hProcess;
    p->pid = pi.dwProcessId;
    p->job = job;
    p->out_r = out_r;
    p->err_r = err_r;
    if (in_len > 0) {
        struct feeder *f = malloc(sizeof *f);
        uint8_t *data = malloc(in_len);
        if (f && data) {
            memcpy(data, in, in_len);
            f->h = in_w; f->data = data; f->len = in_len;
            p->in_thread = CreateThread(NULL, 0, feed_input, f, 0, NULL);
            if (!p->in_thread) { free(f); free(data); CloseHandle(in_w); }
        } else {
            free(f); free(data); CloseHandle(in_w);
        }
    } else {
        CloseHandle(in_w);
    }
    p->start_ms = mono_ms();
    p->timeout_ms = timeout_ms;
    return 0;
}

/* 読める分だけ読む（待たない）。パイプが閉じたら閉じる */
static void drain(HANDLE *h, uint8_t **buf, size_t *len, size_t *cap) {
    uint8_t tmp[65536];
    while (*h) {
        DWORD avail = 0;
        if (!PeekNamedPipe(*h, NULL, 0, NULL, &avail, NULL)) { CloseHandle(*h); *h = NULL; return; }
        if (avail == 0) return;
        DWORD got = 0;
        if (!ReadFile(*h, tmp, avail < sizeof tmp ? avail : (DWORD)sizeof tmp, &got, NULL) || got == 0) { CloseHandle(*h); *h = NULL; return; }
        if (*len + got <= TSR_PROC_OUT_MAX) append_buf(buf, len, cap, tmp, got);
    }
}

static void kill_child(struct tsr_proc *p) {
    if (p->failed) return;
    if (p->job) TerminateJobObject(p->job, 137);
    TerminateProcess(p->proc, 137);
}

/* 1 回分の処理：出力を読み、時間切れを調べる。終わっていれば 1 */
static int step(struct tsr_proc *p) {
    if (p->failed) return 1;
    drain(&p->out_r, &p->ob, &p->ol, &p->oc);
    drain(&p->err_r, &p->eb, &p->el, &p->ec);
    if (p->timeout_ms > 0 && !p->timed_out && mono_ms() - p->start_ms > p->timeout_ms) {
        p->timed_out = 1;
        kill_child(p);
    }
    return WaitForSingleObject(p->proc, 0) == WAIT_OBJECT_0;
}

static void finish(struct tsr_proc *p, int32_t *res, uint8_t **out, size_t *out_len, uint8_t **err, size_t *err_len) {
    /* 子が終わった後に残った出力を読み切る（孫が出力をつないだままでも待たない） */
    drain(&p->out_r, &p->ob, &p->ol, &p->oc);
    drain(&p->err_r, &p->eb, &p->el, &p->ec);
    if (p->out_r) CloseHandle(p->out_r);
    if (p->err_r) CloseHandle(p->err_r);
    DWORD code = 127;
    if (!p->failed) GetExitCodeProcess(p->proc, &code);
    if (p->in_thread) {
        /* 子が読まずに終わったら、書込みのスレッドは書けずに戻る */
        WaitForSingleObject(p->in_thread, 1000);
        CloseHandle(p->in_thread);
    }
    if (p->job) CloseHandle(p->job);
    if (p->proc) CloseHandle(p->proc);
    res[0] = (int32_t)code;
    res[1] = p->timed_out;
    *out = p->ob; *out_len = p->ol; *err = p->eb; *err_len = p->el;
    memset(p, 0, sizeof *p);
}

/* 子プロセスを実行し、終了を待って標準出力・標準エラー出力を集める（tsr_rt.c と同じ約束） */
int32_t tsr_process_run(const uint8_t *argv_buf, size_t argv_len, size_t argc,
                        const uint8_t *cwd, size_t cwd_len,
                        const uint8_t *env_buf, size_t env_len, size_t envc,
                        const uint8_t *in, size_t in_len, uint64_t timeout_ms,
                        int32_t *res, uint8_t **out, size_t *out_len, uint8_t **err, size_t *err_len) {
    struct tsr_proc p;
    if (start_child(&p, argv_buf, argv_len, argc, cwd, cwd_len, env_buf, env_len, envc, in, in_len, timeout_ms) < 0) {
        /* Linux 版では exec に失敗した子が 127 で終わる。同じ結果にする */
        res[0] = 127; res[1] = 0;
        *out = NULL; *out_len = 0; *err = NULL; *err_len = 0;
        return 0;
    }
    while (!step(&p)) {
        HANDLE w[1] = { p.proc };
        WaitForMultipleObjects(1, w, FALSE, 5);
    }
    finish(&p, res, out, out_len, err, err_len);
    return 0;
}

/* 戻り値：表の番号（0 以上）、-1=起動できなかった、-2=同時に動かせる数を超えた */
int64_t tsr_proc_start(const uint8_t *argv_buf, size_t argv_len, size_t argc,
                       const uint8_t *cwd, size_t cwd_len,
                       const uint8_t *env_buf, size_t env_len, size_t envc,
                       const uint8_t *in, size_t in_len, uint64_t timeout_ms) {
    int slot = -1;
    for (int i = 0; i < TSR_PROC_MAX; i++) if (!tsr_procs[i].used) { slot = i; break; }
    if (slot < 0) { take_limits(); return -2; }
    int rc = start_child(&tsr_procs[slot], argv_buf, argv_len, argc, cwd, cwd_len, env_buf, env_len, envc, in, in_len, timeout_ms);
    if (rc == -2) {
        /* Linux 版では exec に失敗した子が 127 で終わる。同じく「終わった子」として返す */
        memset(&tsr_procs[slot], 0, sizeof tsr_procs[slot]);
        tsr_procs[slot].used = 1;
        tsr_procs[slot].failed = 1;
        return slot;
    }
    if (rc != 0) return -1;
    return slot;
}

/* 戻り値：0=まだ動いている、1=終わった（res・出力を埋めて欄を空ける）、-1=番号が正しくない */
int32_t tsr_proc_poll(int64_t h, int32_t wait_ms, int32_t *res, uint8_t **out, size_t *out_len, uint8_t **err, size_t *err_len) {
    if (h < 0 || h >= TSR_PROC_MAX || !tsr_procs[h].used) return -1;
    struct tsr_proc *p = &tsr_procs[h];
    uint64_t until = mono_ms() + (uint64_t)(wait_ms > 0 ? wait_ms : 0);
    for (;;) {
        size_t before = p->ol + p->el;
        if (step(p)) break;
        if (p->ol + p->el != before || mono_ms() >= until) return 0;
        WaitForSingleObject(p->proc, 2);
    }
    finish(p, res, out, out_len, err, err_len);
    return 1;
}

int32_t tsr_proc_kill(int64_t h) {
    if (h < 0 || h >= TSR_PROC_MAX || !tsr_procs[h].used) return -1;
    kill_child(&tsr_procs[h]);
    return 0;
}

/* ---- 標準入出力を受け継ぐ子（tsr_spawn・tsr_wait・tsr_kill） ---- */
struct spawned { DWORD pid; HANDLE h; int sig; };
#define TSR_SPAWN_MAX 256
static struct spawned g_spawned[TSR_SPAWN_MAX];

static struct spawned *find_spawned(int64_t pid) {
    for (int i = 0; i < TSR_SPAWN_MAX; i++) if (g_spawned[i].h && (int64_t)g_spawned[i].pid == pid) return &g_spawned[i];
    return NULL;
}

int64_t tsr_spawn(const uint8_t *args, size_t len, size_t n) {
    wchar_t *cmd = command_line(args, len, n);
    if (!cmd) return -1;
    STARTUPINFOW si;
    PROCESS_INFORMATION pi;
    memset(&si, 0, sizeof si);
    si.cb = sizeof si;
    BOOL ok = CreateProcessW(NULL, cmd, NULL, NULL, TRUE, CREATE_UNICODE_ENVIRONMENT, NULL, NULL, &si, &pi);
    free(cmd);
    if (!ok) return -1;
    CloseHandle(pi.hThread);
    AcquireSRWLockExclusive(&g_lock);
    for (int i = 0; i < TSR_SPAWN_MAX; i++) {
        if (!g_spawned[i].h) {
            g_spawned[i].pid = pi.dwProcessId;
            g_spawned[i].h = pi.hProcess;
            g_spawned[i].sig = 0;
            ReleaseSRWLockExclusive(&g_lock);
            return (int64_t)pi.dwProcessId;
        }
    }
    ReleaseSRWLockExclusive(&g_lock);
    CloseHandle(pi.hProcess);
    return -1;
}

/* 戻り値：-2=まだ動いている、-1=誤り、それ以外は終了コードか 256+「シグナル」（tsr_kill で止めたとき） */
int64_t tsr_wait(int64_t pid, int32_t block) {
    struct spawned *s = find_spawned(pid);
    if (!s) return -1;
    DWORD r = WaitForSingleObject(s->h, block ? INFINITE : 0);
    if (r == WAIT_TIMEOUT) return -2;
    if (r != WAIT_OBJECT_0) return -1;
    DWORD code = 0;
    GetExitCodeProcess(s->h, &code);
    int sig = s->sig;
    CloseHandle(s->h);
    s->h = NULL;
    return sig ? 256 + sig : (int64_t)code;
}

int32_t tsr_kill(int64_t pid, int32_t sig) {
    struct spawned *s = find_spawned(pid);
    if (!s) return -1;
    if (sig == 0) return 0;
    s->sig = sig;
    return TerminateProcess(s->h, 128u + (UINT)sig) ? 0 : -1;
}

/* std.process.Command.spawn（§13.9.5。tsr_rt.c と同じ約束）：標準入出力を受け継ぐ(0)・捨てる(1)・パイプ(2)・渡したハンドル(3)にして起動し、
 * パイプの親の側のハンドルを fds に入れる。子は tsr_spawn と同じ表に入れ、tsr_wait・tsr_kill で扱う */
int64_t tsr_spawn_stdio(const uint8_t *argv_buf, size_t argv_len, size_t argc,
                        const uint8_t *cwd, size_t cwd_len,
                        const uint8_t *env_buf, size_t env_len, size_t envc,
                        int32_t modes, int64_t *fds) {
    if (argc == 0) return -1;
    wchar_t *cmd = command_line(argv_buf, argv_len, argc);
    wchar_t *env = env_block(env_buf, env_len, envc);
    wchar_t *dir = cwd_len ? wide(cwd, cwd_len) : NULL;
    SECURITY_ATTRIBUTES sa = { sizeof sa, NULL, TRUE };
    HANDLE child[3] = { NULL, NULL, NULL }, parent[3] = { NULL, NULL, NULL };
    int close_child[3] = { 0, 0, 0 };
    int ok = cmd != NULL;
    for (int i = 0; i < 3 && ok; i++) {
        int m = (modes >> (2 * i)) & 3;
        if (m == 0) child[i] = GetStdHandle(i == 0 ? STD_INPUT_HANDLE : i == 1 ? STD_OUTPUT_HANDLE : STD_ERROR_HANDLE);
        if (m == 1) {
            child[i] = CreateFileW(L"NUL", i == 0 ? GENERIC_READ : GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, &sa, OPEN_EXISTING, 0, NULL);
            if (child[i] == INVALID_HANDLE_VALUE) { child[i] = NULL; ok = 0; }
            close_child[i] = 1;
        }
        if (m == 2) {
            HANDLE r = NULL, w = NULL;
            if (!CreatePipe(&r, &w, &sa, 0)) { ok = 0; break; }
            child[i] = i == 0 ? r : w;
            parent[i] = i == 0 ? w : r;
            SetHandleInformation(parent[i], HANDLE_FLAG_INHERIT, 0);
            close_child[i] = 1;
        }
        if (m == 3) {
            child[i] = (HANDLE)(intptr_t)fds[i];
            SetHandleInformation(child[i], HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT);
        }
    }
    STARTUPINFOW si;
    PROCESS_INFORMATION pi;
    memset(&si, 0, sizeof si);
    memset(&pi, 0, sizeof pi);
    si.cb = sizeof si;
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdInput = child[0];
    si.hStdOutput = child[1];
    si.hStdError = child[2];
    if (ok) ok = CreateProcessW(NULL, cmd, NULL, NULL, TRUE, CREATE_UNICODE_ENVIRONMENT, env, dir, &si, &pi);
    free(cmd); free(env); free(dir);
    for (int i = 0; i < 3; i++) {
        if (close_child[i] && child[i]) CloseHandle(child[i]);
        if (((modes >> (2 * i)) & 3) == 3) SetHandleInformation(child[i], HANDLE_FLAG_INHERIT, 0);
    }
    int slot = -1;
    if (ok) {
        CloseHandle(pi.hThread);
        AcquireSRWLockExclusive(&g_lock);
        for (int i = 0; i < TSR_SPAWN_MAX; i++) {
            if (!g_spawned[i].h) { g_spawned[i].pid = pi.dwProcessId; g_spawned[i].h = pi.hProcess; g_spawned[i].sig = 0; slot = i; break; }
        }
        ReleaseSRWLockExclusive(&g_lock);
        if (slot < 0) { TerminateProcess(pi.hProcess, 1); CloseHandle(pi.hProcess); ok = 0; }
    }
    for (int i = 0; i < 3; i++) {
        if (!ok) { if (parent[i]) CloseHandle(parent[i]); fds[i] = -1; }
        else fds[i] = parent[i] ? (int64_t)(intptr_t)parent[i] : -1;
    }
    return ok ? (int64_t)pi.dwProcessId : -1;
}

/* パイプの読み書き。書き手を閉じたパイプを読むと ERROR_BROKEN_PIPE になるので、終わり（0）として返す */
int64_t tsr_pipe_read(int64_t h, uint8_t *buf, size_t len) {
    DWORD got = 0;
    if (!ReadFile((HANDLE)(intptr_t)h, buf, len > 0x40000000u ? 0x40000000u : (DWORD)len, &got, NULL)) {
        return GetLastError() == ERROR_BROKEN_PIPE ? 0 : -1;
    }
    return (int64_t)got;
}
int64_t tsr_pipe_write(int64_t h, const uint8_t *buf, size_t len) {
    DWORD put = 0;
    if (!WriteFile((HANDLE)(intptr_t)h, buf, len > 0x40000000u ? 0x40000000u : (DWORD)len, &put, NULL)) return -1;
    return (int64_t)put;
}
void tsr_pipe_close(int64_t h) { if (h >= 0) CloseHandle((HANDLE)(intptr_t)h); }

/* ---------- ネットワーク（std.net、§13.9.6）。形と誤りの値は runtime/tsr_rt.c と同じ ---------- */
static INIT_ONCE g_wsa_once = INIT_ONCE_STATIC_INIT;
static BOOL CALLBACK wsa_init(PINIT_ONCE o, PVOID p, PVOID *c) {
    (void)o; (void)p; (void)c;
    WSADATA d;
    return WSAStartup(MAKEWORD(2, 2), &d) == 0;
}
static void net_ready(void) { InitOnceExecuteOnce(&g_wsa_once, wsa_init, NULL, NULL); }

static int64_t net_err(int e) {
    switch (e) {
    case WSAECONNREFUSED: return -2;
    case WSAECONNRESET: return -3;
    case WSAEADDRINUSE: return -4;
    case WSAEADDRNOTAVAIL: return -5;
    case WSAETIMEDOUT: case WSAEWOULDBLOCK: return -6;
    case WSAENOTCONN: return -8;
    case WSAESHUTDOWN: return -9;
    case WSAEINVAL: case WSAEAFNOSUPPORT: case WSAEDESTADDRREQ: return -10;
    case WSAECONNABORTED: return -12;
    case WSAEACCES: return -13;
    default: return -1;
    }
}

static int net_to_sa(const uint8_t *a, struct sockaddr_storage *ss) {
    memset(ss, 0, sizeof *ss);
    uint16_t port = (uint16_t)(a[2] | (a[3] << 8));
    if (a[0] == 6) {
        struct sockaddr_in6 *s = (struct sockaddr_in6 *)ss;
        s->sin6_family = AF_INET6;
        s->sin6_port = htons(port);
        memcpy(&s->sin6_scope_id, a + 4, 4);
        uint32_t fl;
        memcpy(&fl, a + 8, 4);
        s->sin6_flowinfo = htonl(fl);
        memcpy(&s->sin6_addr, a + 12, 16);
        return (int)sizeof *s;
    }
    struct sockaddr_in *s = (struct sockaddr_in *)ss;
    s->sin_family = AF_INET;
    s->sin_port = htons(port);
    memcpy(&s->sin_addr, a + 12, 4);
    return (int)sizeof *s;
}

static void net_from_sa(const struct sockaddr *sa, uint8_t *a) {
    memset(a, 0, 32);
    if (sa->sa_family == AF_INET6) {
        const struct sockaddr_in6 *s = (const struct sockaddr_in6 *)sa;
        uint16_t port = ntohs(s->sin6_port);
        uint32_t fl = ntohl(s->sin6_flowinfo);
        a[0] = 6; a[2] = (uint8_t)port; a[3] = (uint8_t)(port >> 8);
        memcpy(a + 4, &s->sin6_scope_id, 4);
        memcpy(a + 8, &fl, 4);
        memcpy(a + 12, &s->sin6_addr, 16);
    } else {
        const struct sockaddr_in *s = (const struct sockaddr_in *)sa;
        uint16_t port = ntohs(s->sin_port);
        a[0] = 4; a[2] = (uint8_t)port; a[3] = (uint8_t)(port >> 8);
        memcpy(a + 12, &s->sin_addr, 4);
    }
}

static SOCKET net_sock(int fam, int type) {
    net_ready();
    /* 子プロセスに受け継がせない */
    return WSASocketW(fam, type, type == SOCK_STREAM ? IPPROTO_TCP : IPPROTO_UDP, NULL, 0, WSA_FLAG_OVERLAPPED | WSA_FLAG_NO_HANDLE_INHERIT);
}

int64_t tsr_net_tcp_connect(const uint8_t *addr, uint64_t timeout_ms) {
    struct sockaddr_storage ss;
    int sl = net_to_sa(addr, &ss);
    SOCKET s = net_sock(ss.ss_family, SOCK_STREAM);
    if (s == INVALID_SOCKET) return net_err(WSAGetLastError());
    if (timeout_ms == 0) {
        if (connect(s, (struct sockaddr *)&ss, sl) != 0) { int e = WSAGetLastError(); closesocket(s); return net_err(e); }
        return (int64_t)s;
    }
    u_long nb = 1;
    ioctlsocket(s, FIONBIO, &nb);
    if (connect(s, (struct sockaddr *)&ss, sl) != 0) {
        int e = WSAGetLastError();
        if (e != WSAEWOULDBLOCK) { closesocket(s); return net_err(e); }
        fd_set w, x;
        FD_ZERO(&w); FD_SET(s, &w);
        FD_ZERO(&x); FD_SET(s, &x);
        struct timeval tv = { (long)(timeout_ms / 1000), (long)((timeout_ms % 1000) * 1000) };
        int n = select(0, NULL, &w, &x, &tv);
        if (n == 0) { closesocket(s); return -6; }
        int se = 0, el = sizeof se;
        if (n < 0 || FD_ISSET(s, &x)) {
            getsockopt(s, SOL_SOCKET, SO_ERROR, (char *)&se, &el);
            closesocket(s);
            return net_err(se ? se : WSAECONNREFUSED);
        }
    }
    nb = 0;
    ioctlsocket(s, FIONBIO, &nb);
    return (int64_t)s;
}

int64_t tsr_net_tcp_listen(const uint8_t *addr) {
    struct sockaddr_storage ss;
    int sl = net_to_sa(addr, &ss);
    SOCKET s = net_sock(ss.ss_family, SOCK_STREAM);
    if (s == INVALID_SOCKET) return net_err(WSAGetLastError());
    BOOL one = TRUE;
    setsockopt(s, SOL_SOCKET, SO_EXCLUSIVEADDRUSE, (const char *)&one, sizeof one);
    if (bind(s, (struct sockaddr *)&ss, sl) != 0 || listen(s, 128) != 0) { int e = WSAGetLastError(); closesocket(s); return net_err(e); }
    return (int64_t)s;
}

int64_t tsr_net_accept(int64_t h, uint8_t *peer) {
    struct sockaddr_storage ss;
    int sl = sizeof ss;
    SOCKET s = accept((SOCKET)h, (struct sockaddr *)&ss, &sl);
    if (s == INVALID_SOCKET) return net_err(WSAGetLastError());
    SetHandleInformation((HANDLE)s, HANDLE_FLAG_INHERIT, 0);
    net_from_sa((struct sockaddr *)&ss, peer);
    return (int64_t)s;
}

int64_t tsr_net_udp_bind(const uint8_t *addr) {
    struct sockaddr_storage ss;
    int sl = net_to_sa(addr, &ss);
    SOCKET s = net_sock(ss.ss_family, SOCK_DGRAM);
    if (s == INVALID_SOCKET) return net_err(WSAGetLastError());
    if (bind(s, (struct sockaddr *)&ss, sl) != 0) { int e = WSAGetLastError(); closesocket(s); return net_err(e); }
    return (int64_t)s;
}

int32_t tsr_net_udp_connect(int64_t h, const uint8_t *addr) {
    struct sockaddr_storage ss;
    int sl = net_to_sa(addr, &ss);
    return connect((SOCKET)h, (struct sockaddr *)&ss, sl) == 0 ? 0 : (int32_t)net_err(WSAGetLastError());
}

static int net_len(size_t len) { return len > 0x7fffffff ? 0x7fffffff : (int)len; }

int64_t tsr_net_recv(int64_t h, uint8_t *buf, size_t len, int32_t peek) {
    int n = recv((SOCKET)h, (char *)buf, net_len(len), peek ? MSG_PEEK : 0);
    if (n == SOCKET_ERROR) {
        int e = WSAGetLastError();
        /* UDP でバッファより大きなデータグラムは切り詰めて返す（POSIX と同じ） */
        if (e == WSAEMSGSIZE) return (int64_t)len;
        if (e == WSAESHUTDOWN) return 0;
        return net_err(e);
    }
    return n;
}

int64_t tsr_net_send(int64_t h, const uint8_t *buf, size_t len) {
    int n = send((SOCKET)h, (const char *)buf, net_len(len), 0);
    return n == SOCKET_ERROR ? net_err(WSAGetLastError()) : (int64_t)n;
}

int64_t tsr_net_send_to(int64_t h, const uint8_t *buf, size_t len, const uint8_t *addr) {
    struct sockaddr_storage ss;
    int sl = net_to_sa(addr, &ss);
    int n = sendto((SOCKET)h, (const char *)buf, net_len(len), 0, (struct sockaddr *)&ss, sl);
    return n == SOCKET_ERROR ? net_err(WSAGetLastError()) : (int64_t)n;
}

int64_t tsr_net_recv_from(int64_t h, uint8_t *buf, size_t len, uint8_t *from, int32_t peek) {
    struct sockaddr_storage ss;
    int sl = sizeof ss;
    int n = recvfrom((SOCKET)h, (char *)buf, net_len(len), peek ? MSG_PEEK : 0, (struct sockaddr *)&ss, &sl);
    if (n == SOCKET_ERROR) {
        int e = WSAGetLastError();
        if (e != WSAEMSGSIZE) return net_err(e);
        n = net_len(len);
    }
    net_from_sa((struct sockaddr *)&ss, from);
    return n;
}

int32_t tsr_net_addr(int64_t h, int32_t which, uint8_t *out) {
    struct sockaddr_storage ss;
    int sl = sizeof ss;
    int r = which ? getpeername((SOCKET)h, (struct sockaddr *)&ss, &sl) : getsockname((SOCKET)h, (struct sockaddr *)&ss, &sl);
    if (r != 0) return (int32_t)net_err(WSAGetLastError());
    net_from_sa((struct sockaddr *)&ss, out);
    return 0;
}

int32_t tsr_net_shutdown(int64_t h, int32_t how) {
    return shutdown((SOCKET)h, how == 0 ? SD_RECEIVE : how == 1 ? SD_SEND : SD_BOTH) == 0 ? 0 : (int32_t)net_err(WSAGetLastError());
}

void tsr_net_close(int64_t h) { if (h >= 0) closesocket((SOCKET)h); }

int64_t tsr_net_dup(int64_t h) {
    WSAPROTOCOL_INFOW pi;
    if (WSADuplicateSocketW((SOCKET)h, GetCurrentProcessId(), &pi) != 0) return net_err(WSAGetLastError());
    SOCKET s = WSASocketW(FROM_PROTOCOL_INFO, FROM_PROTOCOL_INFO, FROM_PROTOCOL_INFO, &pi, 0, WSA_FLAG_OVERLAPPED | WSA_FLAG_NO_HANDLE_INHERIT);
    return s == INVALID_SOCKET ? net_err(WSAGetLastError()) : (int64_t)s;
}

int64_t tsr_net_option(int64_t h, int32_t opt, int32_t get, uint64_t val) {
    SOCKET s = (SOCKET)h;
    int level = opt <= 1 || opt == 3 ? SOL_SOCKET : opt == 2 ? IPPROTO_TCP : IPPROTO_IP;
    int name = opt == 0 ? SO_RCVTIMEO : opt == 1 ? SO_SNDTIMEO : opt == 2 ? TCP_NODELAY : opt == 3 ? SO_BROADCAST : IP_TTL;
    DWORD v = (DWORD)val;
    if (get) {
        int l = sizeof v;
        v = 0;
        if (getsockopt(s, level, name, (char *)&v, &l) != 0) return net_err(WSAGetLastError());
        return (int64_t)v;
    }
    return setsockopt(s, level, name, (const char *)&v, sizeof v) == 0 ? 0 : net_err(WSAGetLastError());
}

int64_t tsr_net_resolve(const uint8_t *host, size_t host_len, uint16_t port, uint8_t *out, size_t max) {
    net_ready();
    char *h = malloc(host_len + 1);
    if (!h) return -1;
    memcpy(h, host, host_len);
    h[host_len] = 0;
    struct addrinfo hints, *res = NULL;
    memset(&hints, 0, sizeof hints);
    hints.ai_family = AF_UNSPEC;
    hints.ai_socktype = SOCK_STREAM;
    int r = getaddrinfo(h, NULL, &hints, &res);
    free(h);
    if (r != 0) return -11;
    size_t n = 0;
    for (struct addrinfo *p = res; p && n < max; p = p->ai_next) {
        if (p->ai_family != AF_INET && p->ai_family != AF_INET6) continue;
        uint8_t a[32];
        net_from_sa(p->ai_addr, a);
        a[2] = (uint8_t)port; a[3] = (uint8_t)(port >> 8);
        int dup = 0;
        for (size_t k = 0; k < n; k++) if (memcmp(out + 32 * k, a, 32) == 0) dup = 1;
        if (!dup) { memcpy(out + 32 * n, a, 32); n++; }
    }
    freeaddrinfo(res);
    return (int64_t)n;
}

int64_t tsr_getpid(void) { return (int64_t)GetCurrentProcessId(); }

/* ---------- スレッド ---------- */

struct thread_start { void (*f)(uint8_t *); uint8_t *arg; };

static DWORD WINAPI thread_entry(LPVOID p) {
    struct thread_start s = *(struct thread_start *)p;
    free(p);
    s.f(s.arg);
    return 0;
}

uint64_t tsr_thread_spawn(const uint8_t *f, uint8_t *arg) {
    struct thread_start *s = malloc(sizeof *s);
    if (!s) tsr_alloc_failed(sizeof *s);
    s->f = (void (*)(uint8_t *))f;
    s->arg = arg;
    /* スタックは Linux 版と同じ 8 MiB（予約だけ。確定は使った分） */
    HANDLE h = CreateThread(NULL, 8u << 20, thread_entry, s, STACK_SIZE_PARAM_IS_A_RESERVATION, NULL);
    if (!h) { free(s); return 0; }
    return (uint64_t)(uintptr_t)h;
}

int32_t tsr_thread_join(uint64_t h) {
    HANDLE t = (HANDLE)(uintptr_t)h;
    DWORD r = WaitForSingleObject(t, INFINITE);
    CloseHandle(t);
    return r == WAIT_OBJECT_0 ? 0 : -1;
}

void tsr_futex_wait(uint32_t *addr, uint32_t expected) {
    WaitOnAddress((volatile VOID *)addr, &expected, sizeof expected, INFINITE);
}

void tsr_futex_wait_ns(uint32_t *addr, uint32_t expected, uint64_t ns) {
    uint64_t ms = (ns + 999999u) / 1000000u;
    WaitOnAddress((volatile VOID *)addr, &expected, sizeof expected, ms >= INFINITE ? INFINITE - 1 : (DWORD)ms);
}

void tsr_futex_wake(uint32_t *addr, uint32_t n) {
    if (n == 1) WakeByAddressSingle(addr);
    else WakeByAddressAll(addr);
}

void tsr_sleep_ns(uint64_t ns) {
    /* 高分解能のタイマーがあれば 100 ns 単位で、なければ ms 単位で眠る */
    HANDLE t = CreateWaitableTimerExW(NULL, NULL, 0x00000002 /* CREATE_WAITABLE_TIMER_HIGH_RESOLUTION */, TIMER_ALL_ACCESS);
    if (t) {
        LARGE_INTEGER due;
        due.QuadPart = -(LONGLONG)((ns + 99) / 100);
        if (due.QuadPart == 0) due.QuadPart = -1;
        if (SetWaitableTimer(t, &due, 0, NULL, NULL, FALSE)) {
            WaitForSingleObject(t, INFINITE);
            CloseHandle(t);
            return;
        }
        CloseHandle(t);
    }
    uint64_t ms = (ns + 999999u) / 1000000u;
    Sleep(ms >= INFINITE ? INFINITE - 1 : (DWORD)ms);
}

void tsr_thread_yield(void) { SwitchToThread(); }

uint64_t tsr_cpu_count(void) {
    DWORD n = GetActiveProcessorCount(ALL_PROCESSOR_GROUPS);
    return n > 0 ? (uint64_t)n : 1;
}

/* ---------- パニックの入口・テスト ---------- */

__attribute__((noreturn, cold)) void tsr_panic_bounds(int64_t idx, int64_t len, const uint8_t *loc, int64_t loclen) {
    static char buf[160];
    int n = snprintf(buf, sizeof buf, "index out of bounds: the len is %lld but the index is %lld", (long long)len, (long long)idx);
    tsr_rt_panic((const uint8_t *)buf, n, loc, loclen);
}

__attribute__((noreturn, cold)) void tsr_panic_msg(const uint8_t *msg, int64_t len, const uint8_t *loc, int64_t loclen) {
    tsr_rt_panic(msg, len, loc, loclen);
}

int64_t tsr_test_index(void) {
    const char *e = getenv("TSR_TEST_INDEX");
    return e ? atoll(e) : -1;
}
