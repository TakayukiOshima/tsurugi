// Linux 互換レイヤ（FR-25）の試験用プログラム。gcc -static -O2 でビルドし、Kura の子プロセスとして動かす。
// 引数なし：引数・環境変数・標準入力・ファイル・ディレクトリ・メモリ・TLS・時刻・乱数を試し、終了コード 3 で終わる
// tcp：ループバックの TCP（poll と非ブロッキングの送受信）。sleep：nanosleep。fault：NULL に書く
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <netinet/in.h>
#include <poll.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/random.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/utsname.h>
#include <time.h>
#include <unistd.h>

static __thread int tls_counter = 7;

static long now_ms(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

static int basic(int argc, char **argv) {
    char in[64] = {0};
    ssize_t n = read(0, in, sizeof in - 1);
    char cwd[256];
    if (!getcwd(cwd, sizeof cwd)) strcpy(cwd, "?");
    const char *x = getenv("LX_X");
    printf("args=%d first=%s x=%s stdin=%s cwd=%s\n", argc, argc > 1 ? argv[1] : "-", x ? x : "-", n > 0 ? in : "-", cwd);
    // ファイル
    FILE *f = fopen("in.txt", "r");
    char line[64] = {0};
    if (f) { if (!fgets(line, sizeof line, f)) line[0] = 0; fclose(f); }
    mkdir("sub", 0755);
    f = fopen("sub/out.txt", "w");
    if (f) { fprintf(f, "%s+linux", line); fclose(f); }
    int fd = open("tmp.txt", O_CREAT | O_WRONLY | O_TRUNC, 0644);
    if (write(fd, "temp", 4) != 4) return 1;
    close(fd);
    rename("tmp.txt", "moved.txt");
    unlink("gone.txt");
    struct stat st;
    int st_ok = stat("moved.txt", &st) == 0 && st.st_size == 4 && S_ISREG(st.st_mode);
    int denied = open("/etc/hello.txt", O_RDONLY) < 0 && errno == ENOENT;
    int entries = 0;
    DIR *d = opendir(".");
    if (d) { struct dirent *e; while ((e = readdir(d))) if (e->d_name[0] != '.') entries++; closedir(d); }
    printf("file=%s stat=%d dir=%d denied=%d\n", line, st_ok, entries, denied);
    // メモリ：brk（小さい確保）と mmap（大きい確保）
    long sum = 0;
    for (int i = 0; i < 2000; i++) { char *p = malloc(100 + i); memset(p, 1, 100 + i); sum += p[i]; if (i % 3) free(p); }
    char *big = malloc(24 << 20);
    memset(big, 2, 24 << 20);
    sum += big[(24 << 20) - 1];
    free(big);
    char *big2 = malloc(8 << 20);
    sum += big2 ? 1 : 0;
    printf("mem=%ld\n", sum);
    // TLS・時刻・乱数・uname
    tls_counter += 1;
    unsigned char r[16];
    long got = getrandom(r, sizeof r, 0);
    struct utsname u;
    uname(&u);
    time_t t = time(NULL);
    printf("tls=%d random=%ld year_ok=%d sys=%s pid=%d\n", tls_counter, got, t > 1700000000, u.sysname, getpid() > 0);
    fprintf(stderr, "to stderr\n");
    return 3;
}

static int tcp(void) {
    int l = socket(AF_INET, SOCK_STREAM, 0);
    struct sockaddr_in a = {0};
    a.sin_family = AF_INET;
    a.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    if (l < 0 || bind(l, (struct sockaddr *)&a, sizeof a) < 0 || listen(l, 4) < 0) { printf("tcp=listen-failed errno=%d\n", errno); return 1; }
    socklen_t al = sizeof a;
    getsockname(l, (struct sockaddr *)&a, &al);
    int c = socket(AF_INET, SOCK_STREAM, 0);
    if (connect(c, (struct sockaddr *)&a, sizeof a) < 0) { printf("tcp=connect-failed errno=%d\n", errno); return 1; }
    struct pollfd p = {l, POLLIN, 0};
    if (poll(&p, 1, 5000) != 1) { printf("tcp=poll-failed\n"); return 1; }
    int s = accept(l, NULL, NULL);
    fcntl(c, F_SETFL, O_NONBLOCK);
    fcntl(s, F_SETFL, O_NONBLOCK);
    enum { N = 200000 };
    static char out[N], in[N];
    for (int i = 0; i < N; i++) out[i] = (char)(i * 7);
    size_t sent = 0, recvd = 0;
    long t0 = now_ms();
    while (recvd < N && now_ms() - t0 < 20000) {
        struct pollfd ps[2] = {{c, sent < N ? POLLOUT : 0, 0}, {s, POLLIN, 0}};
        poll(ps, 2, 1000);
        if (sent < N) { ssize_t k = send(c, out + sent, N - sent, 0); if (k > 0) sent += k; }
        ssize_t k = recv(s, in + recvd, N - recvd, 0);
        if (k > 0) recvd += k;
    }
    int same = recvd == N && memcmp(in, out, N) == 0;
    close(c);
    close(s);
    close(l);
    printf("tcp=%s bytes=%zu\n", same ? "ok" : "bad", recvd);
    return same ? 0 : 1;
}

int main(int argc, char **argv) {
    if (argc > 1 && strcmp(argv[1], "tcp") == 0) return tcp();
    if (argc > 1 && strcmp(argv[1], "sleep") == 0) {
        long t0 = now_ms();
        struct timespec ts = {0, 200000000};
        nanosleep(&ts, NULL);
        printf("slept=%ld\n", now_ms() - t0);
        return 0;
    }
    if (argc > 1 && strcmp(argv[1], "fault") == 0) { *(volatile int *)0 = 1; return 0; }
    return basic(argc, argv);
}
