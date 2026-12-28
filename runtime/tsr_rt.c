/* Tsurugi ランタイム（詳細設計書 12章 std.sys の実装）
 * OS とのやり取りだけをここに閉じ込め、その上の API は Tsurugi で書く。
 * 実行前の静的初期化処理は持たない（起動時間 1ms 以内、N-P-04）。 */
#define _GNU_SOURCE
#include <stdint.h>
#include <stddef.h>
#include <stdlib.h>
#include <string.h>
#include <stdio.h>
#include <unistd.h>
#include <time.h>
#include <fcntl.h>
#include <sys/stat.h>
#include <dirent.h>
#include <errno.h>
#include <poll.h>
#include <signal.h>
#include <sys/wait.h>
#include <sys/resource.h>
#include <spawn.h>
#include <pthread.h>
#include <sched.h>
#if defined(__linux__)
#include <sys/syscall.h>
/* musl はカーネルのヘッダを持たないので、futex の定数はここで定義する（値は Linux の ABI） */
#ifndef FUTEX_WAIT_PRIVATE
#define FUTEX_WAIT_PRIVATE 128
#define FUTEX_WAKE_PRIVATE 129
#endif
#endif
extern char **environ;
#if defined(__GLIBC__)
#include <execinfo.h>
#endif

extern int32_t tsr_main(void);
extern void tsr_rt_panic(const uint8_t *msg, int64_t len, const uint8_t *loc, int64_t loclen) __attribute__((noreturn));

static int g_argc;
static char **g_argv;
/* パニック中かはスレッドごと（別スレッドのパニックを二重パニックと取り違えない） */
static _Thread_local int g_panicking;
static const void *g_hook;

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

int main(int argc, char **argv) {
    g_argc = argc;
    g_argv = argv;
    int r = (int)tsr_main();
    tls_run_main_dtor();
    return r;
}

void tsr_write(int32_t fd, const uint8_t *p, size_t len) {
    while (len > 0) {
        ssize_t n = write(fd, p, len);
        if (n <= 0) return;
        p += n;
        len -= (size_t)n;
    }
}

/* 標準入力（std.io）。先読みのバッファはプロセスで1つで、すべてのスレッドが共有する。
   len バイトまで読んで、読んだバイト数を返す（0 は終わり、-1 は誤り）。line が 0 でなければ改行を読んだ所で止まる。
   line が 0 なら、バッファが空になった後は読める分だけ（少なくとも 1 バイト）返す */
static uint8_t g_in[65536];
static size_t g_in_pos, g_in_len;
static pthread_mutex_t g_in_lock = PTHREAD_MUTEX_INITIALIZER;

int64_t tsr_stdin_read(uint8_t *buf, size_t len, int32_t line) {
    pthread_mutex_lock(&g_in_lock);
    size_t done = 0;
    int64_t r = 0;
    while (done < len) {
        if (g_in_pos == g_in_len) {
            if (done > 0 && !line) break;
            ssize_t n;
            do { n = read(0, g_in, sizeof g_in); } while (n < 0 && errno == EINTR);
            if (n < 0) { r = done > 0 ? 0 : -1; break; }
            if (n == 0) break;
            g_in_pos = 0;
            g_in_len = (size_t)n;
        }
        uint8_t c = g_in[g_in_pos++];
        buf[done++] = c;
        if (line && c == '\n') break;
    }
    pthread_mutex_unlock(&g_in_lock);
    return r < 0 ? -1 : (int64_t)done;
}

/* 標準入力の先読みのバッファの中身を、読み進めずに buf に写す（StdinLock の fill_buf、§13.9.1）。
   空なら OS から読み足す。終わりなら 0、誤りなら -1 */
int64_t tsr_stdin_peek(uint8_t *buf, size_t len) {
    pthread_mutex_lock(&g_in_lock);
    int64_t r = 0;
    if (g_in_pos == g_in_len) {
        ssize_t n;
        do { n = read(0, g_in, sizeof g_in); } while (n < 0 && errno == EINTR);
        if (n < 0) r = -1;
        else { g_in_pos = 0; g_in_len = (size_t)n; }
    }
    if (r == 0) {
        size_t k = g_in_len - g_in_pos < len ? g_in_len - g_in_pos : len;
        memcpy(buf, g_in + g_in_pos, k);
        r = (int64_t)k;
    }
    pthread_mutex_unlock(&g_in_lock);
    return r;
}

/* 先読みのバッファを n バイト読み進める（StdinLock の consume） */
void tsr_stdin_consume(size_t n) {
    pthread_mutex_lock(&g_in_lock);
    g_in_pos = g_in_len - g_in_pos < n ? g_in_len : g_in_pos + n;
    pthread_mutex_unlock(&g_in_lock);
}

/* プロパティテストの子プロセス（tsr_fork_quiet）では、パニックをコアダンプなしの終了にする */
static int g_quiet_child;

__attribute__((noreturn)) void tsr_abort(void) {
    fflush(stdout);
    if (g_quiet_child) _exit(101);
    abort();
}

int64_t tsr_fork_quiet(void) {
    fflush(NULL);
    pid_t p = fork();
    if (p == 0) {
        g_quiet_child = 1;
        int fd = open("/dev/null", O_WRONLY);
        if (fd >= 0) { dup2(fd, 1); dup2(fd, 2); close(fd); }
    }
    return (int64_t)p;
}

int32_t tsr_wait_status(int64_t pid) {
    int st;
    while (waitpid((pid_t)pid, &st, 0) < 0) {
        if (errno != EINTR) return -1;
    }
    if (WIFEXITED(st)) return WEXITSTATUS(st);
    if (WIFSIGNALED(st)) return 128 + WTERMSIG(st);
    return -1;
}

__attribute__((noreturn)) void tsr_exit_now(int32_t code) { _exit(code); }

__attribute__((noreturn)) void tsr_exit(int32_t code) {
    exit(code);
}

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
#if defined(__GLIBC__)
    void *frames[64];
    int n = backtrace(frames, 64);
    static const char head[] = "stack backtrace:\n";
    tsr_write(2, (const uint8_t *)head, sizeof(head) - 1);
    backtrace_symbols_fd(frames, n, 2);
#endif
}

/* 浮動小数点の最短表現（往復で同じ値に戻る最小の桁数） */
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

__attribute__((noreturn)) void tsr_alloc_failed(size_t size);

/* 精度・指数表記つきの浮動小数点の書式化（§13.3）。
 * mode: 0 固定小数点（prec 桁）、1 指数（e）、2 指数（E）。+4 で f32（最短表現の判定を f32 で行う）。
 * 指数表記で prec == UINT64_MAX なら最短表現。出力は "1.5e3" の形（指数に + や先頭の 0 を付けない）。
 * 必要な長さを返し、cap バイトまで buf に書く。 */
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

size_t tsr_argc(void) { return (size_t)g_argc; }

const uint8_t *tsr_argv(size_t i, size_t *len) {
    if ((int)i >= g_argc) { *len = 0; return NULL; }
    *len = strlen(g_argv[i]);
    return (const uint8_t *)g_argv[i];
}

const uint8_t *tsr_getenv(const uint8_t *name, size_t name_len, size_t *out_len) {
    char key[512];
    if (name_len >= sizeof key) return NULL;
    memcpy(key, name, name_len);
    key[name_len] = 0;
    const char *v = getenv(key);
    if (!v) return NULL;
    *out_len = strlen(v);
    return (const uint8_t *)v;
}

/* i 番目の環境変数 "名前=値"（なければ NULL） */
const uint8_t *tsr_env_at(size_t i, size_t *out_len) {
    for (size_t k = 0; environ && environ[k]; k++) {
        if (k == i) { *out_len = strlen(environ[k]); return (const uint8_t *)environ[k]; }
    }
    return NULL;
}

uint8_t *tsr_read_file(const uint8_t *path, size_t path_len, size_t *out_len) {
    char p[4096];
    if (path_len >= sizeof p) return NULL;
    memcpy(p, path, path_len);
    p[path_len] = 0;
    int fd = open(p, O_RDONLY);
    if (fd < 0) return NULL;
    struct stat st;
    if (fstat(fd, &st) != 0) { close(fd); return NULL; }
    size_t cap = (size_t)st.st_size + 1, len = 0;
    uint8_t *buf = malloc(cap);
    if (!buf) { close(fd); return NULL; }
    for (;;) {
        if (len == cap) {
            cap *= 2;
            uint8_t *nb = realloc(buf, cap);
            if (!nb) { free(buf); close(fd); return NULL; }
            buf = nb;
        }
        ssize_t n = read(fd, buf + len, cap - len);
        if (n < 0) { free(buf); close(fd); return NULL; }
        if (n == 0) break;
        len += (size_t)n;
    }
    close(fd);
    *out_len = len;
    return buf;
}

int32_t tsr_write_file(const uint8_t *path, size_t path_len, const uint8_t *data, size_t len) {
    char p[4096];
    if (path_len >= sizeof p) return -1;
    memcpy(p, path, path_len);
    p[path_len] = 0;
    int fd = open(p, O_WRONLY | O_CREAT | O_TRUNC, 0644);
    if (fd < 0) return -1;
    while (len > 0) {
        ssize_t n = write(fd, data, len);
        if (n <= 0) { close(fd); return -1; }
        data += n;
        len -= (size_t)n;
    }
    close(fd);
    return 0;
}

static int path_cstr(char *dst, size_t cap, const uint8_t *p, size_t len) {
    if (len >= cap) return -1;
    memcpy(dst, p, len);
    dst[len] = 0;
    return 0;
}

/* 0=なし、1=ファイル、2=ディレクトリ */
int32_t tsr_path_kind(const uint8_t *path, size_t path_len) {
    char p[4096];
    if (path_cstr(p, sizeof p, path, path_len)) return 0;
    struct stat st;
    if (stat(p, &st) != 0) return 0;
    return S_ISDIR(st.st_mode) ? 2 : 1;
}

int32_t tsr_create_dir_all(const uint8_t *path, size_t path_len) {
    char p[4096];
    if (path_cstr(p, sizeof p, path, path_len)) return -1;
    for (size_t i = 1; i <= path_len; i++) {
        if (p[i] == '/' || p[i] == 0) {
            char c = p[i];
            p[i] = 0;
            struct stat st;
            if (stat(p, &st) != 0 && mkdir(p, 0700) != 0) return -1;
            p[i] = c;
        }
    }
    return 0;
}

int32_t tsr_remove_file(const uint8_t *path, size_t path_len) {
    char p[4096];
    if (path_cstr(p, sizeof p, path, path_len)) return -1;
    return unlink(p) == 0 ? 0 : -1;
}

/* メタデータ（§13.9.1）：out[0]=種類（1 ファイル・2 ディレクトリ・3 シンボリックリンク・4 その他）、out[1]=大きさ、
 * out[2]=更新時刻（UNIX 時刻のナノ秒）、out[3]=読み取り専用なら 1、out[4]=許可の bit（st_mode & 07777）。
 * follow が 0 ならリンクをたどらない */
int32_t tsr_path_meta(const uint8_t *path, size_t path_len, int32_t follow, uint64_t *out) {
    char p[4096];
    if (path_cstr(p, sizeof p, path, path_len)) return -1;
    struct stat st;
    if ((follow ? stat(p, &st) : lstat(p, &st)) != 0) return -1;
    out[0] = S_ISREG(st.st_mode) ? 1 : S_ISDIR(st.st_mode) ? 2 : S_ISLNK(st.st_mode) ? 3 : 4;
    out[1] = (uint64_t)st.st_size;
    int64_t ns = (int64_t)st.st_mtim.tv_sec * 1000000000LL + st.st_mtim.tv_nsec;
    out[2] = ns < 0 ? 0 : (uint64_t)ns;
    out[3] = (st.st_mode & 0222) == 0;
    out[4] = (uint64_t)(st.st_mode & 07777);
    return 0;
}

/* シンボリックリンク link を作り、original を指す（original は書いたまま記録する。is_dir は Windows 用） */
int32_t tsr_symlink(const uint8_t *orig, size_t orig_len, const uint8_t *lnk, size_t lnk_len, int32_t is_dir) {
    (void)is_dir;
    char a[4096], b[4096];
    if (path_cstr(a, sizeof a, orig, orig_len) || path_cstr(b, sizeof b, lnk, lnk_len)) return -1;
    return symlink(a, b) == 0 ? 0 : -1;
}

/* ハードリンク link を作り、original と同じファイルを指す */
int32_t tsr_hard_link(const uint8_t *orig, size_t orig_len, const uint8_t *lnk, size_t lnk_len) {
    char a[4096], b[4096];
    if (path_cstr(a, sizeof a, orig, orig_len) || path_cstr(b, sizeof b, lnk, lnk_len)) return -1;
    return link(a, b) == 0 ? 0 : -1;
}

/* シンボリックリンクが記録している行き先（malloc 領域、NUL 終端なし）。リンクでなければ NULL */
uint8_t *tsr_read_link(const uint8_t *path, size_t path_len, size_t *out_len) {
    char p[4096];
    if (path_cstr(p, sizeof p, path, path_len)) return NULL;
    size_t cap = 256;
    for (;;) {
        char *buf = malloc(cap);
        if (!buf) return NULL;
        ssize_t n = readlink(p, buf, cap);
        if (n < 0) { int e = errno; free(buf); errno = e; return NULL; }
        if ((size_t)n < cap) { *out_len = (size_t)n; return (uint8_t *)buf; }
        free(buf);
        cap *= 2;
    }
}

/* 許可の bit を設定する（chmod。リンクはたどる） */
int32_t tsr_set_mode(const uint8_t *path, size_t path_len, uint32_t mode) {
    char p[4096];
    if (path_cstr(p, sizeof p, path, path_len)) return -1;
    return chmod(p, (mode_t)(mode & 07777)) == 0 ? 0 : -1;
}

int32_t tsr_create_dir(const uint8_t *path, size_t path_len) {
    char p[4096];
    if (path_cstr(p, sizeof p, path, path_len)) return -1;
    return mkdir(p, 0777) == 0 ? 0 : -1;
}

/* 空のディレクトリだけを消す */
int32_t tsr_remove_dir(const uint8_t *path, size_t path_len) {
    char p[4096];
    if (path_cstr(p, sizeof p, path, path_len)) return -1;
    return rmdir(p) == 0 ? 0 : -1;
}

/* 内容と許可の bit を写す。写したバイト数（失敗なら -1） */
int64_t tsr_copy_file(const uint8_t *from, size_t from_len, const uint8_t *to, size_t to_len) {
    char a[4096], b[4096];
    if (path_cstr(a, sizeof a, from, from_len) || path_cstr(b, sizeof b, to, to_len)) return -1;
    int in = open(a, O_RDONLY | O_CLOEXEC);
    if (in < 0) return -1;
    struct stat st;
    if (fstat(in, &st) != 0 || S_ISDIR(st.st_mode)) { close(in); return -1; }
    int out = open(b, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, st.st_mode & 07777);
    if (out < 0) { close(in); return -1; }
    char buf[65536];
    int64_t total = 0;
    for (;;) {
        ssize_t n = read(in, buf, sizeof buf);
        if (n == 0) break;
        if (n < 0) { if (errno == EINTR) continue; total = -1; break; }
        char *q = buf;
        while (n > 0) {
            ssize_t w = write(out, q, (size_t)n);
            if (w < 0) { if (errno == EINTR) continue; total = -1; break; }
            q += w; n -= w; total += w;
        }
        if (total < 0) break;
    }
    if (total >= 0) fchmod(out, st.st_mode & 07777);
    close(in);
    if (close(out) != 0) total = -1;
    return total;
}

int32_t tsr_chdir(const uint8_t *path, size_t path_len) {
    char p[4096];
    if (path_cstr(p, sizeof p, path, path_len)) return -1;
    return chdir(p) == 0 ? 0 : -1;
}

/* 環境変数の設定・削除（std.env.set_var・remove_var は unsafe：他のスレッドが同時に読み書きしないこと） */
int32_t tsr_setenv(const uint8_t *name, size_t name_len, const uint8_t *val, size_t val_len) {
    char *k = malloc(name_len + 1), *v = malloc(val_len + 1);
    if (!k || !v) { free(k); free(v); return -1; }
    memcpy(k, name, name_len); k[name_len] = 0;
    memcpy(v, val, val_len); v[val_len] = 0;
    int r = setenv(k, v, 1);
    free(k); free(v);
    return r == 0 ? 0 : -1;
}

int32_t tsr_unsetenv(const uint8_t *name, size_t name_len) {
    char *k = malloc(name_len + 1);
    if (!k) return -1;
    memcpy(k, name, name_len); k[name_len] = 0;
    int r = unsetenv(k);
    free(k);
    return r == 0 ? 0 : -1;
}

int32_t tsr_rename_file(const uint8_t *from, size_t from_len, const uint8_t *to, size_t to_len) {
    char a[4096], b[4096];
    if (path_cstr(a, sizeof a, from, from_len) || path_cstr(b, sizeof b, to, to_len)) return -1;
    return rename(a, b) == 0 ? 0 : -1;
}

/* 書込み権限を所有者だけにしたファイルへ書く（鍵などの保存用） */
int32_t tsr_write_file_private(const uint8_t *path, size_t path_len, const uint8_t *data, size_t len) {
    char p[4096];
    if (path_cstr(p, sizeof p, path, path_len)) return -1;
    int fd = open(p, O_WRONLY | O_CREAT | O_TRUNC, 0600);
    if (fd < 0) return -1;
    while (len > 0) {
        ssize_t n = write(fd, data, len);
        if (n <= 0) { close(fd); return -1; }
        data += n;
        len -= (size_t)n;
    }
    close(fd);
    return 0;
}

/* ファイルを開く。mode 0=読込み、1=読み書き（なければ作る） */
int32_t tsr_file_open(const uint8_t *path, size_t path_len, int32_t mode) {
    char p[4096];
    if (path_cstr(p, sizeof p, path, path_len)) return -1;
    /* 0: 読込み、1: 読み書き（なければ作る）、2: 書込み（なければ作り、あれば空にする） */
    if (mode == 2) return open(p, O_RDWR | O_CREAT | O_TRUNC, 0644);
    return mode == 0 ? open(p, O_RDONLY) : open(p, O_RDWR | O_CREAT, 0600);
}

/* OpenOptions で開く（§13.9.4）。flags：1 読込み、2 書込み、4 なければ作る、8 必ず新しく作る、16 空にする */
int32_t tsr_file_open_ex(const uint8_t *path, size_t path_len, int32_t flags) {
    char p[4096];
    if (path_cstr(p, sizeof p, path, path_len)) { errno = ENAMETOOLONG; return -1; }
    int o = (flags & 1) && (flags & 2) ? O_RDWR : (flags & 2) ? O_WRONLY : O_RDONLY;
    if (flags & 8) o |= O_CREAT | O_EXCL;
    else if (flags & 4) o |= O_CREAT;
    if (flags & 16) o |= O_TRUNC;
    return open(p, o | O_CLOEXEC, 0644);
}

/* 正規の絶対パス（§13.9.4）：シンボリックリンク・`.`・`..` を解決する。なければ NULL */
uint8_t *tsr_realpath(const uint8_t *path, size_t path_len, size_t *out_len) {
    char p[4096];
    if (path_cstr(p, sizeof p, path, path_len)) { errno = ENAMETOOLONG; return NULL; }
    char *r = realpath(p, NULL);
    if (!r) return NULL;
    *out_len = strlen(r);
    return (uint8_t *)r;
}

int64_t tsr_file_read_at(int32_t fd, uint8_t *buf, size_t len, uint64_t off) {
    size_t done = 0;
    while (done < len) {
        ssize_t n = pread(fd, buf + done, len - done, (off_t)(off + done));
        if (n < 0) return -1;
        if (n == 0) break;
        done += (size_t)n;
    }
    return (int64_t)done;
}

int64_t tsr_file_write_at(int32_t fd, const uint8_t *buf, size_t len, uint64_t off) {
    size_t done = 0;
    while (done < len) {
        ssize_t n = pwrite(fd, buf + done, len - done, (off_t)(off + done));
        if (n <= 0) return -1;
        done += (size_t)n;
    }
    return (int64_t)done;
}

/* 長さを変える（File.set_len、§13.9.4） */
int32_t tsr_file_set_len(int32_t fd, uint64_t size) {
    return ftruncate(fd, (off_t)size) == 0 ? 0 : -1;
}

int64_t tsr_file_len(int32_t fd) {
    struct stat st;
    if (fstat(fd, &st) != 0) return -1;
    return (int64_t)st.st_size;
}

int32_t tsr_file_sync(int32_t fd) { return fsync(fd) == 0 ? 0 : -1; }
int32_t tsr_file_close(int32_t fd) { return close(fd) == 0 ? 0 : -1; }

/* ディレクトリの項目一覧。各項目は「種別（'d' / 'f'）＋名前＋\0」を連ねた malloc 領域で返す。"." と ".." は含めない */
uint8_t *tsr_read_dir(const uint8_t *path, size_t path_len, size_t *out_len) {
    char p[4096];
    if (path_cstr(p, sizeof p, path, path_len)) return NULL;
    DIR *d = opendir(p);
    if (!d) return NULL;
    size_t cap = 256, len = 0;
    uint8_t *buf = malloc(cap);
    if (!buf) { closedir(d); return NULL; }
    struct dirent *e;
    while ((e = readdir(d)) != NULL) {
        if (strcmp(e->d_name, ".") == 0 || strcmp(e->d_name, "..") == 0) continue;
        size_t n = strlen(e->d_name);
        int is_dir = 0;
        if (e->d_type == DT_DIR) is_dir = 1;
        else if (e->d_type == DT_UNKNOWN || e->d_type == DT_LNK) {
            char full[4096];
            struct stat st;
            if (snprintf(full, sizeof full, "%s/%s", p, e->d_name) < (int)sizeof full && stat(full, &st) == 0) is_dir = S_ISDIR(st.st_mode);
        }
        while (len + n + 2 > cap) {
            cap *= 2;
            uint8_t *nb = realloc(buf, cap);
            if (!nb) { free(buf); closedir(d); return NULL; }
            buf = nb;
        }
        buf[len++] = is_dir ? 'd' : 'f';
        memcpy(buf + len, e->d_name, n);
        len += n;
        buf[len++] = 0;
    }
    closedir(d);
    *out_len = len;
    return buf;
}

static int remove_tree(const char *p) {
    struct stat st;
    if (lstat(p, &st) != 0) return errno == ENOENT ? 0 : -1;
    if (!S_ISDIR(st.st_mode)) return unlink(p) == 0 ? 0 : -1;
    DIR *d = opendir(p);
    if (!d) return -1;
    struct dirent *e;
    int rc = 0;
    while ((e = readdir(d)) != NULL) {
        if (strcmp(e->d_name, ".") == 0 || strcmp(e->d_name, "..") == 0) continue;
        char full[4096];
        if (snprintf(full, sizeof full, "%s/%s", p, e->d_name) >= (int)sizeof full) { rc = -1; continue; }
        if (remove_tree(full) != 0) rc = -1;
    }
    closedir(d);
    if (rmdir(p) != 0) rc = -1;
    return rc;
}

/* ディレクトリを中身ごと削除する（存在しなければ成功）。シンボリックリンクはたどらない */
int32_t tsr_remove_dir_all(const uint8_t *path, size_t path_len) {
    char p[4096];
    if (path_cstr(p, sizeof p, path, path_len)) return -1;
    return remove_tree(p);
}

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

/* ---- 子プロセスの資源の上限（std.process.Limits） ----
 * std は tsr_proc_limits で次に起動する子の上限を渡し、tsr_process_run・tsr_proc_start がそれを使って消す。
 * メモリは RLIMIT_DATA（ヒープと無名の書込み可能な領域。予約だけの仮想領域は数えない）、
 * 優先度は nice 10、CPU の割合は親が子のプロセスグループの CPU 時間を /proc から数え、使いすぎたら SIGSTOP・
 * 取り戻したら SIGCONT で止め動かす（1 秒ごとの区切り。cgroup を使えない環境でも働く）。
 * 外部通信の帯域は Linux では強制しない（Kura では親が子のソケットの操作を代わりに行うときに絞る） */
static uint64_t tsr_mono_ms(void);
struct tsr_limits { uint32_t cpu_pct; uint64_t mem_mib; uint64_t net_kbps; int32_t low; };
static struct tsr_limits tsr_pending_limits;

void tsr_proc_limits(uint32_t cpu_pct, uint64_t mem_mib, uint64_t net_kbps, int32_t low) {
    tsr_pending_limits.cpu_pct = cpu_pct;
    tsr_pending_limits.mem_mib = mem_mib;
    tsr_pending_limits.net_kbps = net_kbps;
    tsr_pending_limits.low = low;
}

static struct tsr_limits tsr_take_limits(void) {
    struct tsr_limits l = tsr_pending_limits;
    memset(&tsr_pending_limits, 0, sizeof tsr_pending_limits);
    return l;
}

/* fork した子の中で、exec の前に呼ぶ */
static void tsr_apply_child_limits(const struct tsr_limits *l) {
    if (l->mem_mib > 0) {
        struct rlimit r;
        r.rlim_cur = r.rlim_max = (rlim_t)(l->mem_mib << 20);
        setrlimit(RLIMIT_DATA, &r);
    }
    if (l->low) { errno = 0; (void)setpriority(PRIO_PROCESS, 0, 10); }
}

/* プロセスグループ pgid の CPU 時間の合計（ミリ秒）。終わって回収された子孫の分（cutime・cstime）も含む */
static uint64_t tsr_group_cpu_ms(pid_t pgid) {
    DIR *d = opendir("/proc");
    if (!d) return 0;
    long hz = sysconf(_SC_CLK_TCK);
    if (hz <= 0) hz = 100;
    uint64_t ticks = 0;
    struct dirent *e;
    char path[64], buf[1024];
    while ((e = readdir(d)) != NULL) {
        if (e->d_name[0] < '1' || e->d_name[0] > '9') continue;
        snprintf(path, sizeof path, "/proc/%s/stat", e->d_name);
        int fd = open(path, O_RDONLY | O_CLOEXEC);
        if (fd < 0) continue;
        ssize_t n = read(fd, buf, sizeof buf - 1);
        close(fd);
        if (n <= 0) continue;
        buf[n] = 0;
        /* comm は括弧で囲まれ空白を含みうるので、最後の ')' の後から数える：3 state 4 ppid 5 pgrp ... 14 utime 15 stime 16 cutime 17 cstime */
        char *q = strrchr(buf, ')');
        if (!q) continue;
        q += 2;
        unsigned long long f[16];
        int k = 0;
        char *t = q;
        while (k < 16 && *t) {
            while (*t == ' ') t++;
            if (k == 0) { f[k++] = 0; while (*t && *t != ' ') t++; continue; }
            f[k++] = strtoull(t, &t, 10);
        }
        if (k < 16) continue;
        /* f[0]=state f[1]=ppid f[2]=pgrp ... f[11]=utime f[12]=stime f[13]=cutime f[14]=cstime */
        if ((pid_t)f[2] != pgid) continue;
        ticks += f[11] + f[12] + f[13] + f[14];
    }
    closedir(d);
    return ticks * 1000ull / (uint64_t)hz;
}

struct tsr_throttle { uint32_t pct; uint64_t win_start, win_cpu, last; int stopped; };

/* CPU の割合の上限を守らせる。10 ms ごとに数え、1 秒ごとに区切り直す */
static void tsr_throttle_tick(struct tsr_throttle *t, pid_t pgid, uint64_t now) {
    if (t->pct == 0 || t->pct >= 100) return;
    if (t->last != 0 && now - t->last < 10) return;
    t->last = now;
    uint64_t cpu = tsr_group_cpu_ms(pgid);
    if (t->win_start == 0) { t->win_start = now; t->win_cpu = cpu; return; }
    uint64_t used = cpu > t->win_cpu ? cpu - t->win_cpu : 0;
    uint64_t allowed = (now - t->win_start) * t->pct / 100;
    if (!t->stopped && used > allowed + 10) { kill(-pgid, SIGSTOP); t->stopped = 1; }
    else if (t->stopped && used <= allowed) { kill(-pgid, SIGCONT); t->stopped = 0; }
    if (!t->stopped && now - t->win_start >= 1000) { t->win_start = now; t->win_cpu = cpu; }
}

static void tsr_throttle_release(struct tsr_throttle *t, pid_t pgid) {
    if (t->stopped) { kill(-pgid, SIGCONT); t->stopped = 0; }
}

/* 子プロセスを実行し、終了を待って標準出力・標準エラー出力を集める。
 * argv・envp は「\0 で終わる文字列」を連ねたもの（envp は追加・上書きする変数 "K=V"）。
 * timeout_ms > 0 で時間を超えたら SIGKILL する。戻り値：0=実行した、-1=起動できなかった。
 * res[0]=終了コード（シグナルなら 128+番号）、res[1]=時間切れなら 1 */
int32_t tsr_process_run(const uint8_t *argv_buf, size_t argv_len, size_t argc,
                        const uint8_t *cwd, size_t cwd_len,
                        const uint8_t *env_buf, size_t env_len, size_t envc,
                        const uint8_t *in, size_t in_len, uint64_t timeout_ms,
                        int32_t *res, uint8_t **out, size_t *out_len, uint8_t **err, size_t *err_len) {
    struct tsr_limits lim = tsr_take_limits();
    if (argc == 0) return -1;
    char **argv = calloc(argc + 1, sizeof(char *));
    char *abuf = malloc(argv_len + 1);
    char *ebuf = malloc(env_len + 1);
    if (!argv || !abuf || !ebuf) { free(argv); free(abuf); free(ebuf); return -1; }
    memcpy(abuf, argv_buf, argv_len);
    abuf[argv_len] = 0;
    memcpy(ebuf, env_buf, env_len);
    ebuf[env_len] = 0;
    size_t off = 0;
    for (size_t i = 0; i < argc; i++) { argv[i] = abuf + off; off += strlen(abuf + off) + 1; }
    char dir[4096];
    int has_dir = cwd_len > 0 && path_cstr(dir, sizeof dir, cwd, cwd_len) == 0;
    int pin[2], pout[2], perr[2];
    if (pipe(pin) || pipe(pout) || pipe(perr)) { free(argv); free(abuf); free(ebuf); return -1; }
    pid_t pid = fork();
    if (pid < 0) { free(argv); free(abuf); free(ebuf); return -1; }
    if (pid == 0) {
        dup2(pin[0], 0); dup2(pout[1], 1); dup2(perr[1], 2);
        close(pin[0]); close(pin[1]); close(pout[0]); close(pout[1]); close(perr[0]); close(perr[1]);
        setpgid(0, 0);
        tsr_apply_child_limits(&lim);
        if (has_dir && chdir(dir) != 0) _exit(127);
        size_t eo = 0;
        for (size_t i = 0; i < envc; i++) { putenv(ebuf + eo); eo += strlen(ebuf + eo) + 1; }
        execvp(argv[0], argv);
        _exit(127);
    }
    setpgid(pid, pid);
    struct tsr_throttle thr;
    memset(&thr, 0, sizeof thr);
    thr.pct = lim.cpu_pct;
    close(pin[0]); close(pout[1]); close(perr[1]);
    fcntl(pin[1], F_SETFL, O_NONBLOCK);
    signal(SIGPIPE, SIG_IGN);
    size_t in_off = 0;
    if (in_len == 0) { close(pin[1]); pin[1] = -1; }
    uint8_t *ob = NULL, *eb = NULL;
    size_t ol = 0, oc = 0, el = 0, ec = 0;
    int open_out = 1, open_err = 1, timed_out = 0;
    struct timespec t0;
    clock_gettime(CLOCK_MONOTONIC, &t0);
    while (open_out || open_err) {
        struct pollfd fds[3];
        int nf = 0, iout = -1, ierr = -1, iin = -1;
        if (open_out) { fds[nf].fd = pout[0]; fds[nf].events = POLLIN; iout = nf++; }
        if (open_err) { fds[nf].fd = perr[0]; fds[nf].events = POLLIN; ierr = nf++; }
        if (pin[1] >= 0) { fds[nf].fd = pin[1]; fds[nf].events = POLLOUT; iin = nf++; }
        int wait_ms = (thr.pct > 0 && thr.pct < 100) ? 10 : 100;
        int r = poll(fds, nf, wait_ms);
        tsr_throttle_tick(&thr, pid, tsr_mono_ms());
        if (r < 0 && errno != EINTR) break;
        uint8_t tmp[65536];
        if (iout >= 0 && (fds[iout].revents & (POLLIN | POLLHUP | POLLERR))) {
            ssize_t n = read(pout[0], tmp, sizeof tmp);
            if (n > 0) append_buf(&ob, &ol, &oc, tmp, (size_t)n); else { open_out = 0; close(pout[0]); }
        }
        if (ierr >= 0 && (fds[ierr].revents & (POLLIN | POLLHUP | POLLERR))) {
            ssize_t n = read(perr[0], tmp, sizeof tmp);
            if (n > 0) append_buf(&eb, &el, &ec, tmp, (size_t)n); else { open_err = 0; close(perr[0]); }
        }
        if (iin >= 0 && (fds[iin].revents & (POLLOUT | POLLERR | POLLHUP))) {
            ssize_t n = write(pin[1], in + in_off, in_len - in_off);
            if (n > 0) in_off += (size_t)n;
            if (n < 0 && errno != EAGAIN) in_off = in_len;
            if (in_off >= in_len) { close(pin[1]); pin[1] = -1; }
        }
        if (timeout_ms > 0) {
            struct timespec t1;
            clock_gettime(CLOCK_MONOTONIC, &t1);
            uint64_t el_ms = (uint64_t)(t1.tv_sec - t0.tv_sec) * 1000ull + (uint64_t)((t1.tv_nsec - t0.tv_nsec) / 1000000);
            if (el_ms > timeout_ms && !timed_out) { timed_out = 1; kill(-pid, SIGKILL); kill(pid, SIGKILL); }
        }
    }
    if (pin[1] >= 0) close(pin[1]);
    /* 出力を閉じた後も動き続ける子がいるので、止めていれば動かしてから待つ */
    tsr_throttle_release(&thr, pid);
    int st = 0;
    while (waitpid(pid, &st, 0) < 0 && errno == EINTR) {}
    res[0] = WIFEXITED(st) ? WEXITSTATUS(st) : 128 + (WIFSIGNALED(st) ? WTERMSIG(st) : 0);
    res[1] = timed_out;
    *out = ob; *out_len = ol; *err = eb; *err_len = el;
    free(argv); free(abuf); free(ebuf);
    return 0;
}

/* ---- 待たない子プロセス（std.process.Command.start） ----
 * tsr_process_run と同じ起動のしかたで、標準入出力をつないだまま返す。tsr_proc_poll が少しずつ読み書きし、
 * 終わったら（時間切れなら強制終了して）結果を渡して表の欄を空ける。標準出力・標準エラー出力は 64 MiB まで集める。 */
#define TSR_PROC_MAX 64
#define TSR_PROC_OUT_MAX (64u * 1024u * 1024u)
struct tsr_proc {
    int used;
    pid_t pid;
    int in_fd, out_fd, err_fd;
    uint8_t *in; size_t in_len, in_off;
    uint8_t *ob, *eb; size_t ol, oc, el, ec;
    uint64_t start_ms, timeout_ms;
    int timed_out;
    struct tsr_throttle thr;
};
static struct tsr_proc tsr_procs[TSR_PROC_MAX];

static uint64_t tsr_mono_ms(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (uint64_t)t.tv_sec * 1000ull + (uint64_t)t.tv_nsec / 1000000ull;
}

/* 戻り値：表の番号（0 以上）、-1=起動できなかった、-2=同時に動かせる数を超えた */
int64_t tsr_proc_start(const uint8_t *argv_buf, size_t argv_len, size_t argc,
                       const uint8_t *cwd, size_t cwd_len,
                       const uint8_t *env_buf, size_t env_len, size_t envc,
                       const uint8_t *in, size_t in_len, uint64_t timeout_ms) {
    struct tsr_limits lim = tsr_take_limits();
    if (argc == 0) return -1;
    int slot = -1;
    for (int i = 0; i < TSR_PROC_MAX; i++) if (!tsr_procs[i].used) { slot = i; break; }
    if (slot < 0) return -2;
    char **argv = calloc(argc + 1, sizeof(char *));
    char *abuf = malloc(argv_len + 1);
    char *ebuf = malloc(env_len + 1);
    uint8_t *inb = in_len ? malloc(in_len) : NULL;
    if (!argv || !abuf || !ebuf || (in_len && !inb)) { free(argv); free(abuf); free(ebuf); free(inb); return -1; }
    memcpy(abuf, argv_buf, argv_len);
    abuf[argv_len] = 0;
    memcpy(ebuf, env_buf, env_len);
    ebuf[env_len] = 0;
    if (in_len) memcpy(inb, in, in_len);
    size_t off = 0;
    for (size_t i = 0; i < argc; i++) { argv[i] = abuf + off; off += strlen(abuf + off) + 1; }
    char dir[4096];
    int has_dir = cwd_len > 0 && path_cstr(dir, sizeof dir, cwd, cwd_len) == 0;
    int pin[2], pout[2], perr[2];
    if (pipe(pin)) { free(argv); free(abuf); free(ebuf); free(inb); return -1; }
    if (pipe(pout)) { close(pin[0]); close(pin[1]); free(argv); free(abuf); free(ebuf); free(inb); return -1; }
    if (pipe(perr)) { close(pin[0]); close(pin[1]); close(pout[0]); close(pout[1]); free(argv); free(abuf); free(ebuf); free(inb); return -1; }
    pid_t pid = fork();
    if (pid < 0) {
        close(pin[0]); close(pin[1]); close(pout[0]); close(pout[1]); close(perr[0]); close(perr[1]);
        free(argv); free(abuf); free(ebuf); free(inb); return -1;
    }
    if (pid == 0) {
        dup2(pin[0], 0); dup2(pout[1], 1); dup2(perr[1], 2);
        close(pin[0]); close(pin[1]); close(pout[0]); close(pout[1]); close(perr[0]); close(perr[1]);
        setpgid(0, 0);
        tsr_apply_child_limits(&lim);
        if (has_dir && chdir(dir) != 0) _exit(127);
        size_t eo = 0;
        for (size_t i = 0; i < envc; i++) { putenv(ebuf + eo); eo += strlen(ebuf + eo) + 1; }
        execvp(argv[0], argv);
        _exit(127);
    }
    /* 親：子と同じプロセスグループにして、時間切れのときにまとめて止められるようにする（子の側の setpgid と競合しても同じ結果） */
    setpgid(pid, pid);
    close(pin[0]); close(pout[1]); close(perr[1]);
    fcntl(pin[1], F_SETFD, FD_CLOEXEC); fcntl(pout[0], F_SETFD, FD_CLOEXEC); fcntl(perr[0], F_SETFD, FD_CLOEXEC);
    fcntl(pin[1], F_SETFL, O_NONBLOCK); fcntl(pout[0], F_SETFL, O_NONBLOCK); fcntl(perr[0], F_SETFL, O_NONBLOCK);
    signal(SIGPIPE, SIG_IGN);
    struct tsr_proc *p = &tsr_procs[slot];
    memset(p, 0, sizeof *p);
    p->used = 1;
    p->pid = pid;
    p->in_fd = pin[1];
    p->out_fd = pout[0];
    p->err_fd = perr[0];
    p->in = inb; p->in_len = in_len; p->in_off = 0;
    if (in_len == 0) { close(p->in_fd); p->in_fd = -1; }
    p->start_ms = tsr_mono_ms();
    p->timeout_ms = timeout_ms;
    p->thr.pct = lim.cpu_pct;
    free(argv); free(abuf); free(ebuf);
    return slot;
}

static void tsr_proc_drain(struct tsr_proc *p, int *fd, uint8_t **buf, size_t *len, size_t *cap) {
    uint8_t tmp[65536];
    for (;;) {
        ssize_t n = read(*fd, tmp, sizeof tmp);
        if (n > 0) { if (*len + (size_t)n <= TSR_PROC_OUT_MAX) append_buf(buf, len, cap, tmp, (size_t)n); continue; }
        if (n < 0 && (errno == EAGAIN || errno == EWOULDBLOCK)) return;
        if (n < 0 && errno == EINTR) continue;
        close(*fd); *fd = -1; return;
    }
    (void)p;
}

/* 戻り値：0=まだ動いている、1=終わった（res・出力を埋めて欄を空ける）、-1=番号が正しくない。
 * wait_ms のあいだ、出力か終了を待つ（0 なら待たない） */
int32_t tsr_proc_poll(int64_t h, int32_t wait_ms, int32_t *res, uint8_t **out, size_t *out_len, uint8_t **err, size_t *err_len) {
    if (h < 0 || h >= TSR_PROC_MAX || !tsr_procs[h].used) return -1;
    struct tsr_proc *p = &tsr_procs[h];
    struct pollfd fds[3];
    int nf = 0;
    if (p->out_fd >= 0) { fds[nf].fd = p->out_fd; fds[nf].events = POLLIN; nf++; }
    if (p->err_fd >= 0) { fds[nf].fd = p->err_fd; fds[nf].events = POLLIN; nf++; }
    if (p->in_fd >= 0) { fds[nf].fd = p->in_fd; fds[nf].events = POLLOUT; nf++; }
    /* CPU の割合に上限があれば、止め動かしを間に合わせるため 10 ms より長くは待たない */
    if (p->thr.pct > 0 && p->thr.pct < 100 && wait_ms > 10) wait_ms = 10;
    if (nf > 0 && wait_ms > 0) { int r = poll(fds, nf, wait_ms); (void)r; }
    tsr_throttle_tick(&p->thr, p->pid, tsr_mono_ms());
    if (p->out_fd >= 0) tsr_proc_drain(p, &p->out_fd, &p->ob, &p->ol, &p->oc);
    if (p->err_fd >= 0) tsr_proc_drain(p, &p->err_fd, &p->eb, &p->el, &p->ec);
    if (p->in_fd >= 0) {
        ssize_t n = write(p->in_fd, p->in + p->in_off, p->in_len - p->in_off);
        if (n > 0) p->in_off += (size_t)n;
        if ((n < 0 && errno != EAGAIN && errno != EINTR) || p->in_off >= p->in_len) { close(p->in_fd); p->in_fd = -1; }
    }
    if (p->timeout_ms > 0 && !p->timed_out && tsr_mono_ms() - p->start_ms > p->timeout_ms) {
        p->timed_out = 1;
        kill(-p->pid, SIGKILL);
        kill(p->pid, SIGKILL);
    }
    /* 出力が閉じても子が残っていることがあるので、終了を確かめてから返す */
    int st = 0;
    pid_t r = waitpid(p->pid, &st, WNOHANG);
    if (r == 0) {
        if (nf == 0 && wait_ms > 0) { struct timespec ts = { 0, (long)(wait_ms < 20 ? wait_ms : 20) * 1000000L }; nanosleep(&ts, NULL); }
        return 0;
    }
    /* 終わった：止めていた子孫があれば動かす。残りの出力を読み切る（孫が出力をつないだままでも待たない） */
    tsr_throttle_release(&p->thr, p->pid);
    if (p->out_fd >= 0) { tsr_proc_drain(p, &p->out_fd, &p->ob, &p->ol, &p->oc); if (p->out_fd >= 0) close(p->out_fd); }
    if (p->err_fd >= 0) { tsr_proc_drain(p, &p->err_fd, &p->eb, &p->el, &p->ec); if (p->err_fd >= 0) close(p->err_fd); }
    if (p->in_fd >= 0) close(p->in_fd);
    if (p->timed_out) kill(-p->pid, SIGKILL);
    if (r < 0) res[0] = 255;
    else res[0] = WIFEXITED(st) ? WEXITSTATUS(st) : 128 + (WIFSIGNALED(st) ? WTERMSIG(st) : 0);
    res[1] = p->timed_out;
    *out = p->ob; *out_len = p->ol; *err = p->eb; *err_len = p->el;
    free(p->in);
    memset(p, 0, sizeof *p);
    return 1;
}

/* 強制終了する（結果は次の tsr_proc_poll で受け取る） */
int32_t tsr_proc_kill(int64_t h) {
    if (h < 0 || h >= TSR_PROC_MAX || !tsr_procs[h].used) return -1;
    kill(-tsr_procs[h].pid, SIGKILL);
    kill(tsr_procs[h].pid, SIGKILL);
    return 0;
}

/* 現在の作業ディレクトリ（malloc 領域） */
/* 直前に失敗した OS の呼出しの誤り（§13.9.1）：(errno << 8) | 種類。種類は std.io の対応表と同じ番号 */
int64_t tsr_last_os_error(void) {
    int e = errno, k;
    switch (e) {
    case ENOENT: k = 11; break;
    case EACCES: case EPERM: case EROFS: k = 13; break;
    case EEXIST: k = 14; break;
    case EISDIR: k = 15; break;
    case ENOTDIR: k = 16; break;
    case ENOTEMPTY: k = 17; break;
    case EINVAL: case ENAMETOOLONG: k = 10; break;
    case ECONNREFUSED: k = 2; break;
    case ECONNRESET: k = 3; break;
    case EPIPE: k = 9; break;
    case ETIMEDOUT: k = 6; break;
    default: k = 1; break;
    }
    return ((int64_t)e << 8) | k;
}

uint8_t *tsr_getcwd(size_t *out_len) {
    char *p = getcwd(NULL, 0);
    if (!p) return NULL;
    *out_len = strlen(p);
    return (uint8_t *)p;
}

/* 子プロセスを起動する。args は NUL 区切りの引数（先頭が実行ファイル）、n は引数の数。失敗なら -1 */
int64_t tsr_spawn(const uint8_t *args, size_t len, size_t n) {
    char *buf = malloc(len + 1);
    if (!buf) return -1;
    memcpy(buf, args, len);
    buf[len] = 0;
    char **argv = calloc(n + 1, sizeof(char *));
    if (!argv) { free(buf); return -1; }
    size_t k = 0;
    char *p = buf;
    while (k < n && p <= buf + len) { argv[k++] = p; p += strlen(p) + 1; }
    argv[k] = NULL;
    pid_t pid;
    int r = posix_spawnp(&pid, argv[0], NULL, NULL, argv, environ);
    free(argv);
    free(buf);
    return r == 0 ? (int64_t)pid : -1;
}

/* std.process.Command.spawn（§13.9.5）：標準入力・標準出力・標準エラー出力を、それぞれ受け継ぐ(0)・捨てる(1)・パイプ(2)・
 * 渡した fd(3) にして起動する。modes = stdin | stdout << 2 | stderr << 4。fds[i] は入力では mode 3 の fd、出力ではパイプの親の側
 * （CLOEXEC。パイプでなければ -1）。作業ディレクトリ（空なら同じ）・環境変数の追加（"K=V" を NUL 区切りで envc 個）も使う。
 * 戻り値：pid（-1=起動できなかった。プログラムが見つからない・実行できないときも、子の exec の失敗をパイプで受け取って -1） */
int64_t tsr_spawn_stdio(const uint8_t *argv_buf, size_t argv_len, size_t argc,
                        const uint8_t *cwd, size_t cwd_len,
                        const uint8_t *env_buf, size_t env_len, size_t envc,
                        int32_t modes, int64_t *fds) {
    if (argc == 0) return -1;
    char **argv = calloc(argc + 1, sizeof(char *));
    char *abuf = malloc(argv_len + 1);
    char *ebuf = malloc(env_len + 1);
    if (!argv || !abuf || !ebuf) { free(argv); free(abuf); free(ebuf); return -1; }
    memcpy(abuf, argv_buf, argv_len);
    abuf[argv_len] = 0;
    memcpy(ebuf, env_buf, env_len);
    ebuf[env_len] = 0;
    size_t off = 0;
    for (size_t i = 0; i < argc; i++) { argv[i] = abuf + off; off += strlen(abuf + off) + 1; }
    char dir[4096];
    int has_dir = cwd_len > 0 && path_cstr(dir, sizeof dir, cwd, cwd_len) == 0;
    int pipes[3][2] = { { -1, -1 }, { -1, -1 }, { -1, -1 } };
    int given[3] = { -1, -1, -1 };
    int ok = 1;
    for (int i = 0; i < 3; i++) {
        int m = (modes >> (2 * i)) & 3;
        if (m == 2 && pipe2(pipes[i], O_CLOEXEC) != 0) ok = 0;
        if (m == 3) given[i] = (int)fds[i];
    }
    int errp[2] = { -1, -1 };
    if (ok && pipe2(errp, O_CLOEXEC) != 0) ok = 0;
    pid_t pid = -1;
    if (ok) pid = fork();
    if (pid == 0) {
        for (int i = 0; i < 3; i++) {
            int m = (modes >> (2 * i)) & 3;
            int fd = -1;
            if (m == 1) fd = open("/dev/null", i == 0 ? O_RDONLY : O_WRONLY);
            if (m == 2) fd = i == 0 ? pipes[i][0] : pipes[i][1];
            if (m == 3) fd = given[i];
            /* 同じ番号なら dup2 は何もせず CLOEXEC が残るので、外す */
            if (m != 0 && fd == i) { fcntl(fd, F_SETFD, 0); continue; }
            if (m != 0 && (fd < 0 || dup2(fd, i) < 0)) { int e = errno; (void)!write(errp[1], &e, sizeof e); _exit(127); }
        }
        if (has_dir && chdir(dir) != 0) { int e = errno; (void)!write(errp[1], &e, sizeof e); _exit(127); }
        size_t eo = 0;
        for (size_t i = 0; i < envc; i++) { putenv(ebuf + eo); eo += strlen(ebuf + eo) + 1; }
        execvp(argv[0], argv);
        int e = errno;
        (void)!write(errp[1], &e, sizeof e);
        _exit(127);
    }
    /* 親：子の側の端を閉じ、exec が成功したか（エラーのパイプが何も書かれずに閉じたか）を見る */
    for (int i = 0; i < 3; i++) {
        int child_end = i == 0 ? pipes[i][0] : pipes[i][1];
        if (child_end >= 0) close(child_end);
    }
    if (errp[1] >= 0) close(errp[1]);
    int failed = pid < 0;
    int child_err = 0;
    if (pid > 0) {
        int e = 0;
        ssize_t n;
        do { n = read(errp[0], &e, sizeof e); } while (n < 0 && errno == EINTR);
        if (n > 0) {
            failed = 1;
            child_err = e;
            int st;
            while (waitpid(pid, &st, 0) < 0 && errno == EINTR) {}
        }
    }
    if (errp[0] >= 0) close(errp[0]);
    for (int i = 0; i < 3; i++) {
        int parent_end = i == 0 ? pipes[i][1] : pipes[i][0];
        if (failed) { if (parent_end >= 0) close(parent_end); fds[i] = -1; }
        else fds[i] = parent_end;
    }
    signal(SIGPIPE, SIG_IGN);
    free(argv); free(abuf); free(ebuf);
    /* 子が exec などに失敗した理由を tsr_last_os_error で読めるようにする */
    if (failed && child_err) errno = child_err;
    return failed ? -1 : (int64_t)pid;
}

/* パイプ・fd の読み書き（ChildStdin・ChildStdout・ChildStderr）。戻り値：バイト数（0=終わり）、-1=誤り */
int64_t tsr_pipe_read(int64_t h, uint8_t *buf, size_t len) {
    ssize_t n;
    do { n = read((int)h, buf, len); } while (n < 0 && errno == EINTR);
    return n < 0 ? -1 : (int64_t)n;
}
int64_t tsr_pipe_write(int64_t h, const uint8_t *buf, size_t len) {
    ssize_t n;
    do { n = write((int)h, buf, len); } while (n < 0 && errno == EINTR);
    return n < 0 ? -1 : (int64_t)n;
}
void tsr_pipe_close(int64_t h) { if (h >= 0) close((int)h); }

/* 子プロセスの終了を待つ。block=0 なら待たない。戻り値：-2=まだ動いている、-1=誤り、
 * それ以外は (終了コード) または 256+シグナル番号 */
int64_t tsr_wait(int64_t pid, int32_t block) {
    int st = 0;
    pid_t r = waitpid((pid_t)pid, &st, block ? 0 : WNOHANG);
    if (r == 0) return -2;
    if (r < 0) return -1;
    if (WIFEXITED(st)) return WEXITSTATUS(st);
    if (WIFSIGNALED(st)) return 256 + WTERMSIG(st);
    return -1;
}

int32_t tsr_kill(int64_t pid, int32_t sig) { return kill((pid_t)pid, sig) == 0 ? 0 : -1; }
int64_t tsr_getpid(void) { return (int64_t)getpid(); }

uint64_t tsr_clock_realtime_ns(void) {
    struct timespec ts;
    clock_gettime(CLOCK_REALTIME, &ts);
    return (uint64_t)ts.tv_sec * 1000000000ull + (uint64_t)ts.tv_nsec;
}

uint64_t tsr_clock_ns(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (uint64_t)ts.tv_sec * 1000000000ull + (uint64_t)ts.tv_nsec;
}

__attribute__((noreturn)) void tsr_alloc_failed(size_t size) {
    char buf[96];
    int n = snprintf(buf, sizeof buf, "memory allocation of %zu bytes failed\n", size);
    tsr_write(2, (const uint8_t *)buf, (size_t)n);
    abort();
}

/* ---- スレッド（std.thread・std.sync、§7.12） ---- */

struct tsr_thread_start {
    void (*f)(uint8_t *);
    uint8_t *arg;
};

static void *tsr_thread_entry(void *p) {
    struct tsr_thread_start s = *(struct tsr_thread_start *)p;
    free(p);
    s.f(s.arg);
    return NULL;
}

/* f(arg) を新しいスレッドで実行する。失敗したら 0 を返す */
uint64_t tsr_thread_spawn(const uint8_t *f, uint8_t *arg) {
    struct tsr_thread_start *s = malloc(sizeof *s);
    if (!s) tsr_alloc_failed(sizeof *s);
    s->f = (void (*)(uint8_t *))f;
    s->arg = arg;
    /* スタックは 8 MiB に揃える（glibc の既定。musl の既定は 128 KiB と小さく、深い再帰で溢れる） */
    pthread_attr_t a;
    pthread_attr_init(&a);
    pthread_attr_setstacksize(&a, 8u << 20);
    pthread_t t;
    int r = pthread_create(&t, &a, tsr_thread_entry, s);
    pthread_attr_destroy(&a);
    if (r != 0) {
        free(s);
        return 0;
    }
    return (uint64_t)t;
}

int32_t tsr_thread_join(uint64_t h) {
    return pthread_join((pthread_t)h, NULL) == 0 ? 0 : -1;
}

/* *addr == expected の間、起こされるまで眠る（起こされずに戻ることもある） */
void tsr_futex_wait(uint32_t *addr, uint32_t expected) {
#if defined(__linux__)
    syscall(SYS_futex, addr, FUTEX_WAIT_PRIVATE, expected, NULL, NULL, 0);
#else
    if (__atomic_load_n(addr, __ATOMIC_SEQ_CST) == expected) sched_yield();
#endif
}

/* *addr == expected の間、起こされるか ns ナノ秒たつまで眠る（起こされずに戻ることもある） */
void tsr_futex_wait_ns(uint32_t *addr, uint32_t expected, uint64_t ns) {
#if defined(__linux__)
    struct timespec ts = {(time_t)(ns / 1000000000u), (long)(ns % 1000000000u)};
    syscall(SYS_futex, addr, FUTEX_WAIT_PRIVATE, expected, &ts, NULL, 0);
#else
    (void)ns;
    if (__atomic_load_n(addr, __ATOMIC_SEQ_CST) == expected) sched_yield();
#endif
}

/* addr で眠っているスレッドを最大 n 個起こす */
void tsr_futex_wake(uint32_t *addr, uint32_t n) {
#if defined(__linux__)
    syscall(SYS_futex, addr, FUTEX_WAKE_PRIVATE, n > 0x7fffffffu ? 0x7fffffff : (int)n, NULL, NULL, 0);
#else
    (void)addr;
    (void)n;
#endif
}

void tsr_sleep_ns(uint64_t ns) {
    struct timespec ts = {(time_t)(ns / 1000000000u), (long)(ns % 1000000000u)};
    while (nanosleep(&ts, &ts) != 0 && errno == EINTR) {
    }
}

void tsr_thread_yield(void) { sched_yield(); }

uint64_t tsr_cpu_count(void) {
    long n = sysconf(_SC_NPROCESSORS_ONLN);
    return n > 0 ? (uint64_t)n : 1;
}

/* 範囲検査の失敗：メッセージを作って Tsurugi のパニック処理（フックを含む）へ渡す */
__attribute__((noreturn, cold)) void tsr_panic_bounds(int64_t idx, int64_t len, const uint8_t *loc, int64_t loclen) {
    static char buf[160];
    int n = snprintf(buf, sizeof buf, "index out of bounds: the len is %lld but the index is %lld", (long long)len, (long long)idx);
    tsr_rt_panic((const uint8_t *)buf, n, loc, loclen);
}

__attribute__((noreturn, cold)) void tsr_panic_msg(const uint8_t *msg, int64_t len, const uint8_t *loc, int64_t loclen) {
    tsr_rt_panic(msg, len, loc, loclen);
}

/* テスト実行：TSR_TEST_INDEX のテストだけを実行する */
int64_t tsr_test_index(void) {
    const char *e = getenv("TSR_TEST_INDEX");
    return e ? atoll(e) : -1;
}

#if !defined(__x86_64__)
/* 128 ビットの検査付き乗算（LLVM の llvm.smul.with.overflow.i128）。x86_64 は libgcc にあるが、AArch64 の
 * libgcc にはないので用意する（LR-10）。オーバーフローしたときも、折り返した積を返す */
__int128 __muloti4(__int128 a, __int128 b, int *overflow) {
    const unsigned __int128 min = (unsigned __int128)1 << 127;
    unsigned __int128 ua = a < 0 ? -(unsigned __int128)a : (unsigned __int128)a;
    unsigned __int128 ub = b < 0 ? -(unsigned __int128)b : (unsigned __int128)b;
    unsigned __int128 wrapped = (unsigned __int128)a * (unsigned __int128)b;
    int neg = (a < 0) != (b < 0);
    *overflow = 0;
    if (ua != 0 && ub > (~(unsigned __int128)0) / ua) {
        *overflow = 1;
    } else {
        unsigned __int128 m = ua * ub;
        if (neg ? m > min : m >= min) {
            *overflow = 1;
        }
    }
    return (__int128)wrapped;
}
#endif

/* ---------- ネットワーク（std.net、§13.9.6） ----------
 * アドレスは std と 32 バイトの形でやり取りする：[0]=4 か 6、[2..4]=ポート（リトルエンディアン）、
 * [4..8]=scope_id、[8..12]=flowinfo、[12..28]=IP（IPv4 は先頭の 4 バイト）。
 * ソケットは i64 の番号で表し、失敗は負の値（-種類：1 その他・2 接続を拒否された・3 接続がリセットされた・4 アドレスが使用中・
 * 5 アドレスを使えない・6 時間切れ・8 接続していない・9 相手が閉じた・10 引数が正しくない・11 名前が見つからない・
 * 12 接続が中断された・13 許可がない）で返す。 */
#include <sys/socket.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <netdb.h>

static int64_t net_err(int e) {
    switch (e) {
    case ECONNREFUSED: return -2;
    case ECONNRESET: return -3;
    case EADDRINUSE: return -4;
    case EADDRNOTAVAIL: return -5;
    case ETIMEDOUT: case EAGAIN: case EINPROGRESS: return -6;
    case ENOTCONN: return -8;
    case EPIPE: return -9;
    case EINVAL: case EAFNOSUPPORT: case EDESTADDRREQ: return -10;
    case ECONNABORTED: return -12;
    case EACCES: case EPERM: return -13;
    default: return -1;
    }
}

static socklen_t net_to_sa(const uint8_t *a, struct sockaddr_storage *ss) {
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
        return sizeof *s;
    }
    struct sockaddr_in *s = (struct sockaddr_in *)ss;
    s->sin_family = AF_INET;
    s->sin_port = htons(port);
    memcpy(&s->sin_addr, a + 12, 4);
    return sizeof *s;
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

/* TCP で接続する。timeout_ms が 0 でなければ、それを過ぎたら -6 */
int64_t tsr_net_tcp_connect(const uint8_t *addr, uint64_t timeout_ms) {
    struct sockaddr_storage ss;
    socklen_t sl = net_to_sa(addr, &ss);
    int fd = socket(ss.ss_family, SOCK_STREAM | SOCK_CLOEXEC, 0);
    if (fd < 0) return net_err(errno);
    signal(SIGPIPE, SIG_IGN);
    if (timeout_ms == 0) {
        int r;
        do { r = connect(fd, (struct sockaddr *)&ss, sl); } while (r < 0 && errno == EINTR);
        if (r < 0) { int e = errno; close(fd); return net_err(e); }
        return fd;
    }
    int fl = fcntl(fd, F_GETFL);
    fcntl(fd, F_SETFL, fl | O_NONBLOCK);
    int r = connect(fd, (struct sockaddr *)&ss, sl);
    if (r < 0 && errno != EINPROGRESS) { int e = errno; close(fd); return net_err(e); }
    if (r < 0) {
        struct pollfd p = { fd, POLLOUT, 0 };
        int n;
        do { n = poll(&p, 1, timeout_ms > 0x7fffffff ? 0x7fffffff : (int)timeout_ms); } while (n < 0 && errno == EINTR);
        if (n == 0) { close(fd); return -6; }
        int e = 0;
        socklen_t el = sizeof e;
        if (n < 0 || getsockopt(fd, SOL_SOCKET, SO_ERROR, &e, &el) != 0) e = errno;
        if (e != 0) { close(fd); return net_err(e); }
    }
    fcntl(fd, F_SETFL, fl);
    return fd;
}

int64_t tsr_net_tcp_listen(const uint8_t *addr) {
    struct sockaddr_storage ss;
    socklen_t sl = net_to_sa(addr, &ss);
    int fd = socket(ss.ss_family, SOCK_STREAM | SOCK_CLOEXEC, 0);
    if (fd < 0) return net_err(errno);
    int one = 1;
    setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &one, sizeof one);
    if (bind(fd, (struct sockaddr *)&ss, sl) != 0 || listen(fd, 128) != 0) { int e = errno; close(fd); return net_err(e); }
    signal(SIGPIPE, SIG_IGN);
    return fd;
}

int64_t tsr_net_accept(int64_t h, uint8_t *peer) {
    struct sockaddr_storage ss;
    socklen_t sl = sizeof ss;
    int fd;
    do { fd = accept4((int)h, (struct sockaddr *)&ss, &sl, SOCK_CLOEXEC); } while (fd < 0 && errno == EINTR);
    if (fd < 0) return net_err(errno);
    net_from_sa((struct sockaddr *)&ss, peer);
    return fd;
}

int64_t tsr_net_udp_bind(const uint8_t *addr) {
    struct sockaddr_storage ss;
    socklen_t sl = net_to_sa(addr, &ss);
    int fd = socket(ss.ss_family, SOCK_DGRAM | SOCK_CLOEXEC, 0);
    if (fd < 0) return net_err(errno);
    if (bind(fd, (struct sockaddr *)&ss, sl) != 0) { int e = errno; close(fd); return net_err(e); }
    return fd;
}

/* 接続した相手（UDP では connect した相手）を決める */
int32_t tsr_net_udp_connect(int64_t h, const uint8_t *addr) {
    struct sockaddr_storage ss;
    socklen_t sl = net_to_sa(addr, &ss);
    return connect((int)h, (struct sockaddr *)&ss, sl) == 0 ? 0 : (int32_t)net_err(errno);
}

int64_t tsr_net_recv(int64_t h, uint8_t *buf, size_t len, int32_t peek) {
    ssize_t n;
    do { n = recv((int)h, buf, len, peek ? MSG_PEEK : 0); } while (n < 0 && errno == EINTR);
    return n < 0 ? net_err(errno) : (int64_t)n;
}

int64_t tsr_net_send(int64_t h, const uint8_t *buf, size_t len) {
    ssize_t n;
    do { n = send((int)h, buf, len, MSG_NOSIGNAL); } while (n < 0 && errno == EINTR);
    return n < 0 ? net_err(errno) : (int64_t)n;
}

int64_t tsr_net_send_to(int64_t h, const uint8_t *buf, size_t len, const uint8_t *addr) {
    struct sockaddr_storage ss;
    socklen_t sl = net_to_sa(addr, &ss);
    ssize_t n;
    do { n = sendto((int)h, buf, len, MSG_NOSIGNAL, (struct sockaddr *)&ss, sl); } while (n < 0 && errno == EINTR);
    return n < 0 ? net_err(errno) : (int64_t)n;
}

int64_t tsr_net_recv_from(int64_t h, uint8_t *buf, size_t len, uint8_t *from, int32_t peek) {
    struct sockaddr_storage ss;
    socklen_t sl = sizeof ss;
    ssize_t n;
    do { n = recvfrom((int)h, buf, len, peek ? MSG_PEEK : 0, (struct sockaddr *)&ss, &sl); } while (n < 0 && errno == EINTR);
    if (n < 0) return net_err(errno);
    net_from_sa((struct sockaddr *)&ss, from);
    return (int64_t)n;
}

/* which：0=自分のアドレス、1=相手のアドレス */
int32_t tsr_net_addr(int64_t h, int32_t which, uint8_t *out) {
    struct sockaddr_storage ss;
    socklen_t sl = sizeof ss;
    int r = which ? getpeername((int)h, (struct sockaddr *)&ss, &sl) : getsockname((int)h, (struct sockaddr *)&ss, &sl);
    if (r != 0) return (int32_t)net_err(errno);
    net_from_sa((struct sockaddr *)&ss, out);
    return 0;
}

/* how：0=読む側、1=書く側、2=両方 */
int32_t tsr_net_shutdown(int64_t h, int32_t how) {
    return shutdown((int)h, how == 0 ? SHUT_RD : how == 1 ? SHUT_WR : SHUT_RDWR) == 0 ? 0 : (int32_t)net_err(errno);
}

void tsr_net_close(int64_t h) { if (h >= 0) close((int)h); }

int64_t tsr_net_dup(int64_t h) {
    int fd = fcntl((int)h, F_DUPFD_CLOEXEC, 0);
    return fd < 0 ? net_err(errno) : fd;
}

/* opt：0=読込みの時間切れ（val はミリ秒、0 はなし）、1=書込みの時間切れ、2=TCP_NODELAY、3=SO_BROADCAST、4=IP_TTL。
 * get が 0 でなければ読んで返す（負なら誤り） */
int64_t tsr_net_option(int64_t h, int32_t opt, int32_t get, uint64_t val) {
    int fd = (int)h;
    if (opt == 0 || opt == 1) {
        int name = opt == 0 ? SO_RCVTIMEO : SO_SNDTIMEO;
        struct timeval tv;
        if (get) {
            socklen_t l = sizeof tv;
            if (getsockopt(fd, SOL_SOCKET, name, &tv, &l) != 0) return net_err(errno);
            return (int64_t)tv.tv_sec * 1000 + tv.tv_usec / 1000;
        }
        tv.tv_sec = (time_t)(val / 1000);
        tv.tv_usec = (suseconds_t)((val % 1000) * 1000);
        return setsockopt(fd, SOL_SOCKET, name, &tv, sizeof tv) == 0 ? 0 : net_err(errno);
    }
    int level = opt == 2 ? IPPROTO_TCP : opt == 3 ? SOL_SOCKET : IPPROTO_IP;
    int name = opt == 2 ? TCP_NODELAY : opt == 3 ? SO_BROADCAST : IP_TTL;
    int v = (int)val;
    if (get) {
        socklen_t l = sizeof v;
        if (getsockopt(fd, level, name, &v, &l) != 0) return net_err(errno);
        return v;
    }
    return setsockopt(fd, level, name, &v, sizeof v) == 0 ? 0 : net_err(errno);
}

/* 名前（か IP の文字列）を引き、アドレスを port 付きで out に 32 バイトずつ最大 max 個書く。戻り値は個数（負は誤り） */
int64_t tsr_net_resolve(const uint8_t *host, size_t host_len, uint16_t port, uint8_t *out, size_t max) {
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
