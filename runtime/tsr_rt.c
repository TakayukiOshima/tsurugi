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
#include <sys/wait.h>
#include <signal.h>
#include <spawn.h>
extern char **environ;
#if defined(__GLIBC__)
#include <execinfo.h>
#endif

extern int32_t tsr_main(void);
extern void tsr_rt_panic(const uint8_t *msg, int64_t len, const uint8_t *loc, int64_t loclen) __attribute__((noreturn));

static int g_argc;
static char **g_argv;
static int g_panicking;
static const void *g_hook;

int main(int argc, char **argv) {
    g_argc = argc;
    g_argv = argv;
    return (int)tsr_main();
}

void tsr_write(int32_t fd, const uint8_t *p, size_t len) {
    while (len > 0) {
        ssize_t n = write(fd, p, len);
        if (n <= 0) return;
        p += n;
        len -= (size_t)n;
    }
}

__attribute__((noreturn)) void tsr_abort(void) {
    fflush(stdout);
    abort();
}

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
    return mode == 0 ? open(p, O_RDONLY) : open(p, O_RDWR | O_CREAT, 0600);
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

int64_t tsr_file_len(int32_t fd) {
    struct stat st;
    if (fstat(fd, &st) != 0) return -1;
    return (int64_t)st.st_size;
}

int32_t tsr_file_sync(int32_t fd) { return fsync(fd) == 0 ? 0 : -1; }
int32_t tsr_file_close(int32_t fd) { return close(fd) == 0 ? 0 : -1; }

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
