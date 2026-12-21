// Linux 互換レイヤ（FR-25）の試験用プログラム。gcc -static -O2 でビルドし、Kura の子プロセスとして動かす。
// 引数なし：引数・環境変数・標準入力・ファイル・ディレクトリ・メモリ・TLS・時刻・乱数を試し、終了コード 3 で終わる
// tcp：ループバックの TCP（poll と非ブロッキングの送受信）。sleep：nanosleep。fault：NULL に書く
// threads：pthread（clone・futex）。mutex・条件変数（期限つきも）・スレッドごとの TLS・malloc・join・gettid
// signals：シグナル（kill・mask・FPU の保存・SIGSEGV からの siglongjmp・setitimer と pause・EINTR・pthread_cancel・sigaltstack）
// abort：abort()（SIGABRT で終わる）
// spawn：子プロセス（posix_spawn とパイプ・標準入出力のつなぎ替え・ENOENT・vfork・FD_CLOEXEC・kill と waitpid）
// exec：execve で自分を別のプログラム（child-exit 9）に替える
// uring：io_uring（NOP・リンクした WRITE と READ・待つ READ・TIMEOUT・ASYNC_CANCEL・CLOSE、syscall を直接使う）
// uring2：io_uring_register（PROBE・固定バッファ・固定ファイル・FILES_UPDATE・UNREGISTER）と SQPOLL（NEED_WAKEUP・SQ_WAKEUP）
// fork：fork（空間の写し：大域変数・ヒープ・スタック。子が書いても親は変わらない）とパイプ・waitpid、fork のあとの execve
// limits：syscall をしないスレッドへのシグナル（setitimer・pthread_kill・SIGTERM）、syscall を続けるスレッドへのシグナル
// （syscall が失われない）、mprotect（見張りのページ・読むだけ・実行・munmap・fork）、100 本のスレッド、開いたファイルの共有
#include <dirent.h>
#include <linux/io_uring.h>
#include <sys/mman.h>
#include <sys/syscall.h>
#include <errno.h>
#include <fcntl.h>
#include <netinet/in.h>
#include <poll.h>
#include <pthread.h>
#include <setjmp.h>
#include <spawn.h>
#include <sys/wait.h>
#include <signal.h>
#include <sys/time.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/random.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/syscall.h>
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

#define WORKERS 5
#define ROUNDS 20000
static pthread_mutex_t mu = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t cv = PTHREAD_COND_INITIALIZER;
static long sum;
static int started, go;
static long tids[WORKERS];

static void *worker(void *arg) {
    long id = (long)arg;
    tls_counter = (int)id * 100;
    tids[id] = syscall(SYS_gettid);
    // 全員がそろうまで条件変数で待つ（最後の 1 つが起こす）
    pthread_mutex_lock(&mu);
    started++;
    if (started == WORKERS) { go = 1; pthread_cond_broadcast(&cv); }
    while (!go) pthread_cond_wait(&cv, &mu);
    pthread_mutex_unlock(&mu);
    char *buf = malloc(4096 + id);
    for (int i = 0; i < ROUNDS; i++) {
        pthread_mutex_lock(&mu);
        sum++;
        pthread_mutex_unlock(&mu);
        if (i % 1000 == 0) sched_yield();
    }
    memset(buf, (int)id, 4096);
    int ok = tls_counter == (int)id * 100 && buf[4095] == (char)id;
    free(buf);
    return (void *)(long)(ok ? id + 1 : 0);
}

static int threads(void) {
    long t0 = now_ms();
    pthread_t th[WORKERS];
    for (long i = 0; i < WORKERS; i++) {
        pthread_attr_t a;
        pthread_attr_init(&a);
        // 0 番は既定のスタック（8 MiB）、ほかは 256 KiB
        if (i > 0) pthread_attr_setstacksize(&a, 256 * 1024);
        if (pthread_create(&th[i], &a, worker, (void *)i) != 0) { printf("create-failed %ld errno=%d\n", i, errno); return 1; }
        pthread_attr_destroy(&a);
    }
    long joined = 0;
    for (int i = 0; i < WORKERS; i++) { void *r; pthread_join(th[i], &r); joined += (long)r; }
    int distinct = 1;
    for (int i = 0; i < WORKERS; i++) {
        if (tids[i] <= 0 || tids[i] == getpid()) distinct = 0;
        for (int j = 0; j < i; j++) if (tids[i] == tids[j]) distinct = 0;
    }
    // 起こす相手のいない期限つきの待ち
    struct timespec dl;
    clock_gettime(CLOCK_REALTIME, &dl);
    dl.tv_nsec += 50000000;
    if (dl.tv_nsec >= 1000000000) { dl.tv_sec++; dl.tv_nsec -= 1000000000; }
    long w0 = now_ms();
    pthread_mutex_lock(&mu);
    int tr = pthread_cond_timedwait(&cv, &mu, &dl);
    pthread_mutex_unlock(&mu);
    long waited = now_ms() - w0;
    // 終わったスレッドの欄を使い直す：作って join を繰り返す
    int again = 0;
    for (int k = 0; k < 40; k++) {
        pthread_t t;
        go = 1; started = 0;
        if (pthread_create(&t, NULL, worker, (void *)0) == 0) { void *r; pthread_join(t, &r); if ((long)r == 1) again++; }
    }
    printf("threads=%d sum=%ld join=%ld tids=%d timed=%s again=%d tls_main=%d ms=%ld\n", WORKERS, sum, joined, distinct,
           tr == ETIMEDOUT && waited >= 40 ? "ok" : "bad", again, tls_counter, now_ms() - t0);
    return sum == (long)WORKERS * ROUNDS + 40L * ROUNDS && joined == 15 && distinct && again == 40 && tls_counter == 7 ? 0 : 1;
}

static volatile sig_atomic_t got_usr1, got_usr2, got_alrm, usr1_code, usr2_code, usr1_pid, was_alt;
static volatile double fpu_in_handler;
static sigjmp_buf segv_env;
static volatile void *segv_addr;
static char altstack[65536];

static void on_usr1(int sig, siginfo_t *si, void *uc) {
    (void)uc;
    got_usr1++;
    usr1_code = si->si_code;
    usr1_pid = si->si_pid;
    // handler の中で FPU・SSE を使う（割り込まれた側の値が壊れないこと）
    volatile double x = 1.0;
    for (int i = 0; i < 10; i++) x = x * 3.5 + sig;
    fpu_in_handler = x;
}
static void on_usr2(int sig, siginfo_t *si, void *uc) { (void)sig; (void)uc; got_usr2++; usr2_code = si->si_code; }
static void on_alrm(int sig) { (void)sig; got_alrm++; }
static void on_segv(int sig, siginfo_t *si, void *uc) { (void)sig; (void)uc; segv_addr = si->si_addr; siglongjmp(segv_env, 1); }
static void alt_handler(int sig) { (void)sig; char here; was_alt = &here >= altstack && &here < altstack + sizeof altstack; }

static void *sleeper(void *arg) {
    (void)arg;
    struct timespec ts = {5, 0};
    long t0 = now_ms();
    int r = nanosleep(&ts, NULL);
    long dt = now_ms() - t0;
    return (void *)(long)(r == -1 && errno == EINTR && dt < 3000 ? 1 : 0);
}
static void *cancelled(void *arg) {
    (void)arg;
    for (;;) { struct timespec ts = {5, 0}; nanosleep(&ts, NULL); }
    return NULL;
}

static int signals(void) {
    struct sigaction sa;
    memset(&sa, 0, sizeof sa);
    sa.sa_sigaction = on_usr1;
    sa.sa_flags = SA_SIGINFO;
    sigaction(SIGUSR1, &sa, NULL);
    sa.sa_sigaction = on_usr2;
    sigaction(SIGUSR2, &sa, NULL);
    // kill：戻る前に handler が動く。FPU の値は保たれる
    volatile double keep = 2.25;
    double before = keep * 7.0;
    kill(getpid(), SIGUSR1);
    int user = got_usr1 == 1 && usr1_code == SI_USER && usr1_pid == getpid() && keep * 7.0 == before && fpu_in_handler > 1000.0;
    // mask：止めている間は届かず、外すと届く（raise は tgkill）
    sigset_t m, old;
    sigemptyset(&m);
    sigaddset(&m, SIGUSR2);
    sigprocmask(SIG_BLOCK, &m, &old);
    raise(SIGUSR2);
    sigset_t pend;
    sigpending(&pend);
    int held = got_usr2 == 0 && sigismember(&pend, SIGUSR2);
    sigprocmask(SIG_SETMASK, &old, NULL);
    int mask = held && got_usr2 == 1 && usr2_code == SI_TKILL;
    // SIGSEGV から siglongjmp で戻る
    sa.sa_sigaction = on_segv;
    sa.sa_flags = SA_SIGINFO | SA_NODEFER;
    sigaction(SIGSEGV, &sa, NULL);
    int segv = 0;
    if (sigsetjmp(segv_env, 1) == 0) { *(volatile int *)16 = 1; } else { segv = segv_addr == (void *)16; }
    signal(SIGSEGV, SIG_DFL);
    // setitimer と pause
    signal(SIGALRM, on_alrm);
    struct itimerval it = {{0, 0}, {0, 100000}};
    long a0 = now_ms();
    setitimer(ITIMER_REAL, &it, NULL);
    int pr = pause();
    long adt = now_ms() - a0;
    int alarm_ok = pr == -1 && errno == EINTR && got_alrm == 1 && adt >= 90 && adt < 2000;
    // 待っている nanosleep を別のスレッドから中断する（SA_RESTART なし）
    pthread_t t;
    pthread_create(&t, NULL, sleeper, NULL);
    struct timespec ts = {0, 100000000};
    nanosleep(&ts, NULL);
    pthread_kill(t, SIGUSR1);
    void *r;
    pthread_join(t, &r);
    int eintr = (long)r == 1 && got_usr1 == 2;
    // pthread_cancel（取り消し点の nanosleep で止まっているスレッド）
    pthread_create(&t, NULL, cancelled, NULL);
    nanosleep(&ts, NULL);
    pthread_cancel(t);
    pthread_join(t, &r);
    int cancel = r == PTHREAD_CANCELED;
    // sigaltstack と SA_ONSTACK
    stack_t ss = {.ss_sp = altstack, .ss_size = sizeof altstack, .ss_flags = 0};
    sigaltstack(&ss, NULL);
    struct sigaction sb;
    memset(&sb, 0, sizeof sb);
    sb.sa_handler = alt_handler;
    sb.sa_flags = SA_ONSTACK;
    sigaction(SIGWINCH, &sb, NULL);
    raise(SIGWINCH);
    int alt = was_alt == 1;
    printf("signals: user=%d mask=%d segv=%d alarm=%d eintr=%d cancel=%d altstack=%d\n", user, mask, segv, alarm_ok, eintr, cancel, alt);
    return user && mask && segv && alarm_ok && eintr && cancel && alt ? 0 : 1;
}

extern char **environ;

static pid_t spawn_args(char **av, posix_spawn_file_actions_t *fa, int *err) {
    pid_t pid = -1;
    *err = posix_spawn(&pid, av[0], fa, NULL, av, environ);
    return pid;
}

static int exit_code(int st) { return WIFEXITED(st) ? WEXITSTATUS(st) : WIFSIGNALED(st) ? 128 + WTERMSIG(st) : -1; }

static int spawn_test(void) {
    int err;
    // 子の標準出力をパイプで受ける
    int out[2];
    pipe(out);
    posix_spawn_file_actions_t fa;
    posix_spawn_file_actions_init(&fa);
    posix_spawn_file_actions_adddup2(&fa, out[1], 1);
    posix_spawn_file_actions_addclose(&fa, out[0]);
    posix_spawn_file_actions_addclose(&fa, out[1]);
    char *a1[] = {"/bin/lxtest", "child-out", "X", NULL};
    pid_t p1 = spawn_args(a1, &fa, &err);
    posix_spawn_file_actions_destroy(&fa);
    close(out[1]);
    char buf[256] = {0};
    size_t got = 0;
    ssize_t n;
    while ((n = read(out[0], buf + got, sizeof buf - 1 - got)) > 0) got += n;
    close(out[0]);
    int st;
    pid_t w1 = waitpid(p1, &st, 0);
    char want[128];
    snprintf(want, sizeof want, "child-out pid=%d ppid=%d arg=X\n", p1, getpid());
    int piped = err == 0 && w1 == p1 && exit_code(st) == 7 && strcmp(buf, want) == 0;
    if (!piped) printf("piped: err=%d w=%d st=%d buf=%s want=%s", err, w1, exit_code(st), buf, want);
    // 子の標準入力にパイプで渡す（子の出力は親の標準出力へ）
    int in[2];
    pipe(in);
    posix_spawn_file_actions_init(&fa);
    posix_spawn_file_actions_adddup2(&fa, in[0], 0);
    posix_spawn_file_actions_addclose(&fa, in[0]);
    posix_spawn_file_actions_addclose(&fa, in[1]);
    char *a2[] = {"/bin/lxtest", "child-in", NULL};
    fflush(stdout);
    pid_t p2 = spawn_args(a2, &fa, &err);
    posix_spawn_file_actions_destroy(&fa);
    close(in[0]);
    write(in[1], "abc", 3);
    close(in[1]);
    pid_t w2 = waitpid(p2, &st, 0);
    int stdin_ok = err == 0 && w2 == p2 && exit_code(st) == 0;
    // ないプログラム
    char *a3[] = {"/bin/nope", NULL};
    spawn_args(a3, NULL, &err);
    int enoent = err == ENOENT;
    // vfork と _exit
    pid_t v = vfork();
    if (v == 0) _exit(5);
    pid_t w4 = waitpid(v, &st, 0);
    int vf = v > 0 && w4 == v && exit_code(st) == 5;
    // FD_CLOEXEC の fd は子に渡らない
    int ce[2];
    pipe2(ce, O_CLOEXEC);
    char fdno[16];
    snprintf(fdno, sizeof fdno, "%d", ce[1]);
    char *a5[] = {"/bin/lxtest", "child-fd", fdno, NULL};
    pid_t p5 = spawn_args(a5, NULL, &err);
    waitpid(p5, &st, 0);
    int cloexec = err == 0 && exit_code(st) == 0;
    close(ce[0]); close(ce[1]);
    // kill と waitpid
    char *a6[] = {"/bin/lxtest", "child-wait", NULL};
    pid_t p6 = spawn_args(a6, NULL, &err);
    struct timespec ts = {0, 100000000};
    nanosleep(&ts, NULL);
    int nohang = waitpid(p6, &st, WNOHANG) == 0;
    kill(p6, SIGTERM);
    waitpid(p6, &st, 0);
    int killed = nohang && exit_code(st) == 143;
    int none = waitpid(-1, &st, WNOHANG) == -1 && errno == ECHILD;
    printf("spawn: piped=%d stdin=%d enoent=%d vfork=%d cloexec=%d kill=%d echild=%d\n", piped, stdin_ok, enoent, vf, cloexec, killed, none);
    return piped && stdin_ok && enoent && vf && cloexec && killed && none ? 0 : 1;
}

struct uring {
    int fd;
    unsigned *sq_head, *sq_tail, *sq_mask, *sq_array, *cq_head, *cq_tail, *cq_mask, *sq_flags;
    struct io_uring_sqe *sqes;
    struct io_uring_cqe *cqes;
};

static int uring_init_p(struct uring *u, unsigned entries, struct io_uring_params *pp);
static int uring_init(struct uring *u, unsigned entries) {
    struct io_uring_params p;
    memset(&p, 0, sizeof p);
    return uring_init_p(u, entries, &p);
}

static int uring_init_p(struct uring *u, unsigned entries, struct io_uring_params *pp) {
    struct io_uring_params p = *pp;
    u->fd = syscall(__NR_io_uring_setup, entries, &p);
    if (u->fd < 0) return -1;
    size_t sz = p.sq_off.array + p.sq_entries * 4;
    size_t csz = p.cq_off.cqes + p.cq_entries * sizeof(struct io_uring_cqe);
    if (csz > sz) sz = csz;
    char *r = mmap(NULL, sz, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_POPULATE, u->fd, IORING_OFF_SQ_RING);
    char *q = mmap(NULL, p.sq_entries * sizeof(struct io_uring_sqe), PROT_READ | PROT_WRITE, MAP_SHARED | MAP_POPULATE, u->fd, IORING_OFF_SQES);
    if (r == MAP_FAILED || q == MAP_FAILED || !(p.features & IORING_FEAT_SINGLE_MMAP)) return -1;
    u->sq_head = (unsigned *)(r + p.sq_off.head);
    u->sq_tail = (unsigned *)(r + p.sq_off.tail);
    u->sq_mask = (unsigned *)(r + p.sq_off.ring_mask);
    u->sq_array = (unsigned *)(r + p.sq_off.array);
    u->sq_flags = (unsigned *)(r + p.sq_off.flags);
    *pp = p;
    u->cq_head = (unsigned *)(r + p.cq_off.head);
    u->cq_tail = (unsigned *)(r + p.cq_off.tail);
    u->cq_mask = (unsigned *)(r + p.cq_off.ring_mask);
    u->cqes = (struct io_uring_cqe *)(r + p.cq_off.cqes);
    u->sqes = (struct io_uring_sqe *)q;
    return 0;
}

static struct io_uring_sqe *uring_sqe(struct uring *u) {
    unsigned t = *u->sq_tail;
    unsigned i = t & *u->sq_mask;
    struct io_uring_sqe *e = &u->sqes[i];
    memset(e, 0, sizeof *e);
    u->sq_array[i] = i;
    __atomic_store_n(u->sq_tail, t + 1, __ATOMIC_RELEASE);
    return e;
}

// SQPOLL 用：中身を書いてから tail を進める（カーネル側のスレッドがすぐ読むため）
static struct io_uring_sqe *uring_sqe_hold(struct uring *u) {
    unsigned i = *u->sq_tail & *u->sq_mask;
    struct io_uring_sqe *e = &u->sqes[i];
    memset(e, 0, sizeof *e);
    u->sq_array[i] = i;
    return e;
}

static void uring_publish(struct uring *u) {
    __atomic_store_n(u->sq_tail, *u->sq_tail + 1, __ATOMIC_RELEASE);
}

static int uring_enter(struct uring *u, unsigned submit, unsigned wait) {
    return syscall(__NR_io_uring_enter, u->fd, submit, wait, wait ? IORING_ENTER_GETEVENTS : 0, NULL, 0);
}

// 完了を 1 つ取る（なければ 0）
static int uring_cqe(struct uring *u, unsigned long long *ud, int *res) {
    unsigned h = *u->cq_head;
    if (h == __atomic_load_n(u->cq_tail, __ATOMIC_ACQUIRE)) return 0;
    struct io_uring_cqe *c = &u->cqes[h & *u->cq_mask];
    *ud = c->user_data;
    *res = c->res;
    __atomic_store_n(u->cq_head, h + 1, __ATOMIC_RELEASE);
    return 1;
}

static int uring_test(void) {
    struct uring u;
    if (uring_init(&u, 8) < 0) { printf("uring: setup failed errno=%d\n", errno); return 1; }
    unsigned long long ud;
    int res;
    // NOP
    struct io_uring_sqe *e = uring_sqe(&u);
    e->opcode = IORING_OP_NOP;
    e->user_data = 1;
    int sub = uring_enter(&u, 1, 1);
    int nop = sub == 1 && uring_cqe(&u, &ud, &res) && ud == 1 && res == 0;
    // リンクした WRITE と READ（同じファイル、位置 0）
    int f = open("uring.txt", O_RDWR | O_CREAT | O_TRUNC, 0644);
    char rb[32] = {0};
    e = uring_sqe(&u);
    e->opcode = IORING_OP_WRITE; e->fd = f; e->addr = (unsigned long)"hello uring"; e->len = 11; e->off = 0;
    e->flags = IOSQE_IO_LINK; e->user_data = 2;
    e = uring_sqe(&u);
    e->opcode = IORING_OP_READ; e->fd = f; e->addr = (unsigned long)rb; e->len = sizeof rb - 1; e->off = 0; e->user_data = 3;
    uring_enter(&u, 2, 2);
    int got2 = 0, got3 = 0;
    while (uring_cqe(&u, &ud, &res)) { if (ud == 2 && res == 11) got2 = 1; if (ud == 3 && res == 11) got3 = 1; }
    int link = got2 && got3 && strcmp(rb, "hello uring") == 0;
    // パイプの READ は書かれるまで待つ（完了はあとで届く）
    int pp[2];
    pipe(pp);
    char pb[16] = {0};
    e = uring_sqe(&u);
    e->opcode = IORING_OP_READ; e->fd = pp[0]; e->addr = (unsigned long)pb; e->len = sizeof pb - 1; e->off = -1; e->user_data = 4;
    uring_enter(&u, 1, 0);
    int early = uring_cqe(&u, &ud, &res);
    write(pp[1], "ping", 4);
    uring_enter(&u, 0, 1);
    int pipe_ok = !early && uring_cqe(&u, &ud, &res) && ud == 4 && res == 4 && strcmp(pb, "ping") == 0;
    // TIMEOUT（50 ms で -ETIME）
    struct __kernel_timespec ts = {0, 50000000};
    long t0 = now_ms();
    e = uring_sqe(&u);
    e->opcode = IORING_OP_TIMEOUT; e->addr = (unsigned long)&ts; e->len = 1; e->user_data = 5;
    uring_enter(&u, 1, 1);
    long dt = now_ms() - t0;
    int timeout = uring_cqe(&u, &ud, &res) && ud == 5 && res == -ETIME && dt >= 40;
    // 待っている POLL_ADD を ASYNC_CANCEL で取り消す
    e = uring_sqe(&u);
    e->opcode = IORING_OP_POLL_ADD; e->fd = pp[0]; e->poll32_events = POLLIN; e->user_data = 6;
    e = uring_sqe(&u);
    e->opcode = IORING_OP_ASYNC_CANCEL; e->addr = 6; e->user_data = 7;
    uring_enter(&u, 2, 2);
    int c6 = 0, c7 = 0;
    while (uring_cqe(&u, &ud, &res)) { if (ud == 6 && res == -ECANCELED) c6 = 1; if (ud == 7 && res == 0) c7 = 1; }
    int cancel = c6 && c7;
    // CLOSE
    e = uring_sqe(&u);
    e->opcode = IORING_OP_CLOSE; e->fd = f; e->user_data = 8;
    uring_enter(&u, 1, 1);
    int close_ok = uring_cqe(&u, &ud, &res) && ud == 8 && res == 0 && fcntl(f, F_GETFD) == -1 && errno == EBADF;
    close(u.fd);
    unlink("uring.txt");
    printf("uring: nop=%d link=%d pipe=%d timeout=%d cancel=%d close=%d\n", nop, link, pipe_ok, timeout, cancel, close_ok);
    return nop && link && pipe_ok && timeout && cancel && close_ok ? 0 : 1;
}

static long uring_reg(struct uring *u, unsigned op, void *arg, unsigned nr) {
    return syscall(__NR_io_uring_register, u->fd, op, arg, nr);
}

// uring2：io_uring_register（PROBE・固定バッファ・固定ファイル・FILES_UPDATE・UNREGISTER）と SQPOLL
static int uring2_test(void) {
    struct uring u;
    if (uring_init(&u, 8) < 0) { printf("uring2: setup failed errno=%d\n", errno); return 1; }
    unsigned long long ud;
    int res;
    // PROBE：READ_FIXED・WRITE が使える
    struct io_uring_probe *pr = calloc(1, sizeof *pr + 256 * sizeof(struct io_uring_probe_op));
    long rp = uring_reg(&u, IORING_REGISTER_PROBE, pr, 256);
    int probe = rp == 0 && pr->last_op >= IORING_OP_WRITE_FIXED && (pr->ops[IORING_OP_READ_FIXED].flags & IO_URING_OP_SUPPORTED)
        && (pr->ops[IORING_OP_WRITE].flags & IO_URING_OP_SUPPORTED);
    // 固定バッファ（2 つ）。2 回目は EBUSY
    static char b0[4096], b1[4096];
    struct iovec iv[2] = {{b0, sizeof b0}, {b1, sizeof b1}};
    long r1 = uring_reg(&u, IORING_REGISTER_BUFFERS, iv, 2);
    long r2 = uring_reg(&u, IORING_REGISTER_BUFFERS, iv, 2);
    int bufs = r1 == 0 && r2 == -1 && errno == EBUSY;
    // 固定ファイル（0 番は空き、1 番がファイル）
    int f = open("uring2.txt", O_RDWR | O_CREAT | O_TRUNC, 0644);
    int fds[2] = {-1, f};
    int files = uring_reg(&u, IORING_REGISTER_FILES, fds, 2) == 0;
    // WRITE_FIXED → READ_FIXED（リンク、固定ファイル 1 番）
    strcpy(b0, "fixed buffer");
    struct io_uring_sqe *e = uring_sqe(&u);
    e->opcode = IORING_OP_WRITE_FIXED; e->fd = 1; e->flags = IOSQE_FIXED_FILE | IOSQE_IO_LINK; e->addr = (unsigned long)b0; e->len = 12; e->off = 0; e->buf_index = 0; e->user_data = 1;
    e = uring_sqe(&u);
    e->opcode = IORING_OP_READ_FIXED; e->fd = 1; e->flags = IOSQE_FIXED_FILE; e->addr = (unsigned long)b1; e->len = 12; e->off = 0; e->buf_index = 1; e->user_data = 2;
    uring_enter(&u, 2, 2);
    int w = 0, rr = 0;
    while (uring_cqe(&u, &ud, &res)) { if (ud == 1 && res == 12) w = 1; if (ud == 2 && res == 12) rr = 1; }
    int fixed = w && rr && memcmp(b1, "fixed buffer", 12) == 0;
    // 登録したバッファの外 → EFAULT、空きの固定ファイル → EBADF
    e = uring_sqe(&u);
    e->opcode = IORING_OP_READ_FIXED; e->fd = 1; e->flags = IOSQE_FIXED_FILE; e->addr = (unsigned long)(b0 + 4090); e->len = 12; e->off = 0; e->buf_index = 0; e->user_data = 3;
    e = uring_sqe(&u);
    e->opcode = IORING_OP_READ; e->fd = 0; e->flags = IOSQE_FIXED_FILE; e->addr = (unsigned long)b1; e->len = 12; e->off = 0; e->user_data = 4;
    uring_enter(&u, 2, 2);
    int efault = 0, ebadf = 0;
    while (uring_cqe(&u, &ud, &res)) { if (ud == 3 && res == -EFAULT) efault = 1; if (ud == 4 && res == -EBADF) ebadf = 1; }
    // FILES_UPDATE で 0 番にもファイルを入れて読む
    struct io_uring_files_update up;
    memset(&up, 0, sizeof up);
    up.offset = 0;
    up.fds = (unsigned long)&f;
    long nu = uring_reg(&u, IORING_REGISTER_FILES_UPDATE, &up, 1);
    memset(b1, 0, 16);
    e = uring_sqe(&u);
    e->opcode = IORING_OP_READ; e->fd = 0; e->flags = IOSQE_FIXED_FILE; e->addr = (unsigned long)b1; e->len = 12; e->off = 0; e->user_data = 5;
    uring_enter(&u, 1, 1);
    int update = nu == 1 && uring_cqe(&u, &ud, &res) && ud == 5 && res == 12 && memcmp(b1, "fixed buffer", 12) == 0;
    // UNREGISTER（2 回目は ENXIO）
    int unreg = uring_reg(&u, IORING_UNREGISTER_BUFFERS, NULL, 0) == 0 && uring_reg(&u, IORING_UNREGISTER_BUFFERS, NULL, 0) == -1 && errno == ENXIO
        && uring_reg(&u, IORING_UNREGISTER_FILES, NULL, 0) == 0;
    close(u.fd);
    // SQPOLL：io_uring_enter を呼ばずに SQE が受け取られ、完了が届く。50 ms 何もしなければ NEED_WAKEUP が立ち、SQ_WAKEUP で動く
    struct uring s;
    struct io_uring_params p;
    memset(&p, 0, sizeof p);
    p.flags = IORING_SETUP_SQPOLL;
    p.sq_thread_idle = 50;
    int sqpoll = 0, wakeup = 0;
    if (uring_init_p(&s, 8, &p) == 0) {
        e = uring_sqe_hold(&s);
        e->opcode = IORING_OP_WRITE; e->fd = f; e->addr = (unsigned long)"sqpoll"; e->len = 6; e->off = 20; e->user_data = 10;
        uring_publish(&s);
        long t0 = now_ms();
        int got = 0;
        while (!got && now_ms() - t0 < 3000) { if (uring_cqe(&s, &ud, &res)) got = ud == 10 && res == 6; }
        char cb[8] = {0};
        sqpoll = got && pread(f, cb, 6, 20) == 6 && memcmp(cb, "sqpoll", 6) == 0;
        t0 = now_ms();
        while (!(__atomic_load_n(s.sq_flags, __ATOMIC_ACQUIRE) & IORING_SQ_NEED_WAKEUP) && now_ms() - t0 < 3000) usleep(10000);
        int slept = (__atomic_load_n(s.sq_flags, __ATOMIC_ACQUIRE) & IORING_SQ_NEED_WAKEUP) != 0;
        e = uring_sqe_hold(&s);
        e->opcode = IORING_OP_NOP; e->user_data = 11;
        uring_publish(&s);
        int n = syscall(__NR_io_uring_enter, s.fd, 1, 1, IORING_ENTER_GETEVENTS | IORING_ENTER_SQ_WAKEUP, NULL, 0);
        wakeup = slept && n == 1 && uring_cqe(&s, &ud, &res) && ud == 11 && res == 0 && !(*s.sq_flags & IORING_SQ_NEED_WAKEUP);
        close(s.fd);
    }
    close(f);
    unlink("uring2.txt");
    printf("uring2: probe=%d bufs=%d files=%d fixed=%d efault=%d ebadf=%d update=%d unreg=%d sqpoll=%d wakeup=%d\n",
        probe, bufs, files, fixed, efault, ebadf, update, unreg, sqpoll, wakeup);
    return probe && bufs && files && fixed && efault && ebadf && update && unreg && sqpoll && wakeup ? 0 : 1;
}

static int fork_global = 42;

static int read_all(int fd, char *b, size_t cap) {
    size_t got = 0;
    ssize_t n;
    while (got < cap - 1 && (n = read(fd, b + got, cap - 1 - got)) > 0) got += n;
    b[got] = 0;
    return (int)got;
}

// cow：fork のコピーオンライト。分け合ったページを親と子がそれぞれ書いても互いに見えない（ゲストの書込み・read の
// 書込みの両方）。最後に、分け合っている子が動いたまま親が execve で区画を譲っても、子はページを使い続けられる
static int cow_test(void) {
    size_t big = 8 << 20;
    char *buf = malloc(big);
    memset(buf, 'A', big);
    int up[2], down[2];
    pipe(up);
    pipe(down);
    fflush(stdout);
    pid_t c = fork();
    if (c < 0) { printf("cow: fork failed errno=%d\n", errno); return 1; }
    if (c == 0) {
        close(up[0]);
        close(down[1]);
        int shared = buf[0] == 'A' && buf[big / 2] == 'A' && buf[big - 1] == 'A';
        buf[0] = 'C';
        write(up[1], "1", 1);
        char t;
        read(down[0], &t, 1);
        // 親が書いたあとも自分の写しは A のまま。read の書込みは自分だけに
        int child = buf[0] == 'C' && buf[big / 2] == 'A';
        int q[2];
        pipe(q);
        write(q[1], "RRRR", 4);
        read(q[0], buf + 4096 * 300, 4);
        int sys = memcmp(buf + 4096 * 300, "RRRR", 4) == 0;
        char m[16];
        int n = snprintf(m, sizeof m, "%d%d%d", shared, child, sys);
        write(up[1], m, n);
        _exit(0);
    }
    close(up[1]);
    close(down[0]);
    char t;
    read(up[0], &t, 1);
    int parent = buf[0] == 'A';
    buf[big / 2] = 'P';
    int q[2];
    pipe(q);
    write(q[1], "SSSS", 4);
    read(q[0], buf + 4096 * 300, 4);
    write(down[1], "1", 1);
    char rs[16];
    read_all(up[0], rs, sizeof rs);
    int st;
    pid_t w = waitpid(c, &st, 0);
    int after = buf[0] == 'A' && buf[big / 2] == 'P' && memcmp(buf + 4096 * 300, "SSSS", 4) == 0 && buf[big - 1] == 'A';
    int ok_child = w == c && exit_code(st) == 0;
    printf("cow: shared=%d child=%d syscall=%d parent=%d\n", ok_child && rs[0] == '1', ok_child && rs[1] == '1', ok_child && rs[2] == '1', parent && after);
    if (!ok_child) printf("cow: w=%d c=%d st=%d rs=%s\n", w, c, exit_code(st), rs);
    // 分け合っている子を残したまま execve する（区画が空いていなければ自分の区画を譲る）
    int kp[2];
    pipe(kp);
    fflush(stdout);
    pid_t k = fork();
    if (k == 0) {
        close(kp[0]);
        usleep(300000);
        int ok = buf[0] == 'A' && buf[big / 2] == 'P' && buf[big - 1] == 'A';
        memset(buf + 4096, 'K', 1 << 20);
        ok = ok && buf[4096] == 'K' && buf[4096 + (1 << 20)] == 'A';
        write(kp[1], ok ? "K1" : "K0", 2);
        _exit(0);
    }
    close(kp[1]);
    char fdn[16];
    snprintf(fdn, sizeof fdn, "%d", kp[0]);
    char *av[] = {"/bin/lxtest", "cow-exec", fdn, NULL};
    execve(av[0], av, environ);
    printf("cow: execve failed errno=%d\n", errno);
    return 1;
}

static int cow_exec(int fd) {
    char b[8];
    read_all(fd, b, sizeof b);
    printf("cow-exec: kept=%d\n", strcmp(b, "K1") == 0);
    return strcmp(b, "K1") == 0 ? 0 : 1;
}

static int fork_test(void) {
    size_t big = 1 << 20;
    char *heap = malloc(big);
    memset(heap, 'h', big);
    volatile int local = 7;
    int p[2];
    pipe(p);
    fflush(stdout);
    pid_t c = fork();
    if (c < 0) { printf("fork failed errno=%d\n", errno); return 1; }
    if (c == 0) {
        close(p[0]);
        int ok = fork_global == 42 && local == 7 && heap[0] == 'h' && heap[big - 1] == 'h' && getppid() > 0 && getpid() != getppid();
        fork_global = 1;
        local = 1;
        heap[0] = 'x';
        char m[64];
        int n = snprintf(m, sizeof m, "child ok=%d pid=%d", ok, getpid());
        write(p[1], m, n);
        close(p[1]);
        printf("forked child prints\n");
        exit(ok ? 11 : 12);
    }
    close(p[1]);
    char buf[128] = {0};
    size_t got = 0;
    ssize_t n;
    while ((n = read(p[0], buf + got, sizeof buf - 1 - got)) > 0) got += n;
    close(p[0]);
    int st;
    pid_t w = waitpid(c, &st, 0);
    char want[64];
    snprintf(want, sizeof want, "child ok=1 pid=%d", c);
    int copy = w == c && exit_code(st) == 11 && strcmp(buf, want) == 0;
    if (!copy) printf("copy: w=%d c=%d st=%d buf=%s\n", w, c, exit_code(st), buf);
    int isolated = fork_global == 42 && local == 7 && heap[0] == 'h';
    // fork のあとの execve（区画が空いていなければ、子は自分の区画を次のプログラムに譲る）
    fflush(stdout);
    pid_t e = fork();
    if (e == 0) {
        char *av[] = {"/bin/lxtest", "child-exit", "6", NULL};
        execve(av[0], av, environ);
        _exit(127);
    }
    int exec_ok = e > 0 && waitpid(e, &st, 0) == e && exit_code(st) == 6;
    if (!exec_ok) printf("exec: e=%d st=%d\n", e, exit_code(st));
    printf("fork: copy=%d isolated=%d exec=%d\n", copy, isolated, exec_ok);
    return copy && isolated && exec_ok ? 0 : 1;
}


// ---------------- limits ----------------

static volatile sig_atomic_t spin_hits, spin_stop;
static volatile long spin_tid, hit_tid;
static void on_spin(int sig) { (void)sig; spin_hits++; hit_tid = syscall(SYS_gettid); spin_stop = 1; }
static void *spinner(void *arg) {
    (void)arg;
    spin_tid = syscall(SYS_gettid);
    // syscall をせずに回る（シグナルの handler が止める）
    volatile unsigned long n = 0;
    while (!spin_stop && n < 3000000000UL) n++;
    return (void *)(long)(spin_stop ? 1 : 0);
}
static volatile sig_atomic_t busy_hits;
static void on_busy(int sig) { (void)sig; busy_hits++; }
static int busy_pipe[2];
static volatile long busy_writes, busy_bad;
static void *busy_writer(void *arg) {
    (void)arg;
    // syscall を続けるスレッド：割り込まれても write は 1 回ずつ（失われず、2 回にならない）
    while (busy_hits < 20) {
        if (write(busy_pipe[1], "x", 1) != 1) busy_bad++;
        busy_writes++;
        if (getpid() <= 0) busy_bad++;
    }
    return NULL;
}
static void *drain(void *arg) {
    long *total = arg;
    char b[4096];
    ssize_t n;
    while ((n = read(busy_pipe[0], b, sizeof b)) > 0) *total += n;
    return NULL;
}

static sigjmp_buf lim_env;
static volatile void *lim_addr;
static volatile int lim_code;
static void on_lim_segv(int sig, siginfo_t *si, void *uc) { (void)sig; (void)uc; lim_addr = si->si_addr; lim_code = si->si_code; siglongjmp(lim_env, 1); }
/// p に書いて（write）・読んで SIGSEGV になるか。なれば 1、番地 a で ACCERR なら 2
static int faults(volatile char *p, int write) {
    lim_addr = 0;
    if (sigsetjmp(lim_env, 1) == 0) { if (write) *p = 1; else { volatile char c = *p; (void)c; } return 0; }
    return lim_addr == (void *)p && lim_code == SEGV_ACCERR ? 2 : 1;
}
static int exec_faults(int (*f)(void), int *out) {
    lim_addr = 0;
    if (sigsetjmp(lim_env, 1) == 0) { *out = f(); return 0; }
    return lim_addr == (void *)f ? 2 : 1;
}

static void *parked(void *arg) {
    pthread_barrier_t *b = arg;
    pthread_barrier_wait(b);
    return (void *)1;
}

static int limits(void) {
    // 1. syscall をせずに計算し続けるスレッドへの SIGALRM（setitimer）
    signal(SIGALRM, on_alrm);
    got_alrm = 0;
    struct itimerval it = {{0, 0}, {0, 100000}};
    setitimer(ITIMER_REAL, &it, NULL);
    volatile unsigned long n = 0;
    while (!got_alrm && n < 3000000000UL) n++;
    int alarm = got_alrm == 1;
    // 2. pthread_kill で計算中のスレッドに（handler はそのスレッドで動く）
    signal(SIGUSR1, on_spin);
    pthread_t t;
    pthread_create(&t, NULL, spinner, NULL);
    struct timespec ts = {0, 50000000};
    while (!spin_tid) nanosleep(&ts, NULL);
    nanosleep(&ts, NULL);
    pthread_kill(t, SIGUSR1);
    void *r;
    pthread_join(t, &r);
    int spin = (long)r == 1 && spin_hits == 1 && hit_tid == spin_tid;
    // 3. syscall を続けるスレッドに 20 回：write が失われも重なりもしない
    signal(SIGUSR2, on_busy);
    pipe(busy_pipe);
    long total = 0;
    pthread_t w, d;
    pthread_create(&d, NULL, drain, &total);
    pthread_create(&w, NULL, busy_writer, NULL);
    struct timespec tick = {0, 10000000};
    while (busy_writes == 0) nanosleep(&tick, NULL);
    for (int i = 0; i < 20; i++) { nanosleep(&tick, NULL); pthread_kill(w, SIGUSR2); }
    pthread_join(w, NULL);
    close(busy_pipe[1]);
    pthread_join(d, NULL);
    close(busy_pipe[0]);
    int busy = busy_hits >= 20 && busy_bad == 0 && total == busy_writes && busy_writes > 20;
    // 4. 計算し続ける子プロセスを SIGTERM で終わらせる
    char *av[] = {"/bin/lxtest", "child-spin", NULL};
    pid_t pid;
    int term = 0;
    if (posix_spawn(&pid, av[0], NULL, NULL, av, environ) == 0) {
        nanosleep(&ts, NULL);
        kill(pid, SIGTERM);
        int st;
        if (waitpid(pid, &st, 0) == pid) term = exit_code(st) == 128 + SIGTERM;
    }
    // 5. mprotect：見張りのページ・読むだけ・実行・munmap
    struct sigaction sa;
    memset(&sa, 0, sizeof sa);
    sa.sa_sigaction = on_lim_segv;
    sa.sa_flags = SA_SIGINFO | SA_NODEFER;
    sigaction(SIGSEGV, &sa, NULL);
    char *p = mmap(NULL, 4 * 4096, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    memset(p, 7, 4 * 4096);
    int guard = mprotect(p + 4096, 4096, PROT_NONE) == 0 && faults(p + 4096, 0) == 2 && faults(p + 4096, 1) == 2
        && faults(p, 1) == 0 && faults(p + 8192, 1) == 0 && p[8192] == 1 && p[0] == 1;
    int ro = mprotect(p + 8192, 4096, PROT_READ) == 0 && faults(p + 8192, 1) == 2 && faults(p + 8192, 0) == 0 && p[8193] == 7;
    // 読むだけのページへ syscall が書けば EFAULT
    int fd = open("/dev/urandom", O_RDONLY);
    int efault = read(fd, p + 8192, 16) == -1 && errno == EFAULT && read(fd, p + 12288, 16) == 16;
    close(fd);
    // 書いた機械語（mov eax, 42; ret）は RX にするまで実行できず、RX にすると書けない
    unsigned char *code = mmap(NULL, 4096, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    static const unsigned char ret42[] = {0xb8, 0x2a, 0x00, 0x00, 0x00, 0xc3};
    memcpy(code, ret42, sizeof ret42);
    int v = 0;
    int nx = exec_faults((int (*)(void))code, &v) == 2;
    int rx = mprotect(code, 4096, PROT_READ | PROT_EXEC) == 0 && exec_faults((int (*)(void))code, &v) == 0 && v == 42 && faults((char *)code, 1) == 2;
    int wx = mprotect(code, 4096, PROT_READ | PROT_WRITE | PROT_EXEC) == -1 && errno == EACCES;
    // munmap した範囲には触れない
    char *q = mmap(NULL, 3 * 4096, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    q[4096] = 3;
    munmap(q + 4096, 4096);
    int unmapped = faults(q + 4096, 0) != 0 && faults(q, 1) == 0 && faults(q + 8192, 1) == 0;
    // fork の子も同じ権限（読むだけのページは書けず、見張りのページに触れない）。書けるページは写しになる
    int forked = 0;
    pid_t c = fork();
    if (c == 0) _exit(faults(p + 8192, 1) == 2 && faults(p + 4096, 0) == 2 && faults(p, 1) == 0 && p[0] == 1 ? 0 : 1);
    if (c > 0) { int st; waitpid(c, &st, 0); forked = exit_code(st) == 0 && faults(p + 4096, 0) == 2 && p[8192] == 1; }
    signal(SIGSEGV, SIG_DFL);
    // 6. 100 本のスレッドが同時にいる（64 KiB のスタック）
    enum { MANY = 100 };
    pthread_barrier_t bar;
    pthread_barrier_init(&bar, NULL, MANY + 1);
    pthread_t many[MANY];
    int made = 0;
    for (int i = 0; i < MANY; i++) {
        pthread_attr_t a;
        pthread_attr_init(&a);
        pthread_attr_setstacksize(&a, 65536);
        if (pthread_create(&many[i], &a, parked, &bar) == 0) made++;
        pthread_attr_destroy(&a);
    }
    if (made == MANY) pthread_barrier_wait(&bar);
    long back = 0;
    for (int i = 0; i < made; i++) { void *rr; pthread_join(many[i], &rr); back += (long)rr; }
    int threads100 = made == MANY && back == MANY;
    // 7. 開いたファイル：ほかの fd からすぐ見え、消されても・名前が変わっても読み書きできる
    int a = open("shared.txt", O_RDWR | O_CREAT | O_TRUNC, 0644);
    int b = open("shared.txt", O_RDONLY);
    char buf[32] = {0};
    write(a, "hello", 5);
    int seen = pread(b, buf, sizeof buf, 0) == 5 && memcmp(buf, "hello", 5) == 0;
    struct stat stt;
    seen = seen && stat("shared.txt", &stt) == 0 && stt.st_size == 5;
    rename("shared.txt", "renamed.txt");
    write(a, "+more", 5);
    int fr = open("renamed.txt", O_RDONLY);
    memset(buf, 0, sizeof buf);
    int renamed = read(fr, buf, sizeof buf) == 10 && memcmp(buf, "hello+more", 10) == 0;
    close(fr);
    unlink("renamed.txt");
    write(a, "!", 1);
    memset(buf, 0, sizeof buf);
    int unlinked = pread(a, buf, sizeof buf, 0) == 11 && memcmp(buf, "hello+more!", 11) == 0 && access("renamed.txt", F_OK) == -1;
    close(a);
    close(b);
    unlinked = unlinked && access("renamed.txt", F_OK) == -1;
    int c1 = open("big.bin", O_RDWR | O_CREAT | O_TRUNC, 0644);
    static char chunk[65536];
    memset(chunk, 'z', sizeof chunk);
    long wrote = 0;
    for (int i = 0; i < 64; i++) wrote += write(c1, chunk, sizeof chunk);
    int big = wrote == 64L * 65536 && fstat(c1, &stt) == 0 && stt.st_size == 64L * 65536 && ftruncate(c1, 100) == 0 && stat("big.bin", &stt) == 0 && stt.st_size == 100;
    close(c1);
    int t2 = open("big.bin", O_WRONLY | O_TRUNC);
    big = big && stat("big.bin", &stt) == 0 && stt.st_size == 0;
    close(t2);
    unlink("big.bin");
    printf("limits: alarm=%d spin=%d busy=%d term=%d guard=%d ro=%d efault=%d nx=%d rx=%d wx=%d unmapped=%d fork=%d threads100=%d seen=%d renamed=%d unlinked=%d big=%d\n",
           alarm, spin, busy, term, guard, ro, efault, nx, rx, wx, unmapped, forked, threads100, seen, renamed, unlinked, big);
    printf("limits-detail: writes=%ld hits=%d bad=%ld total=%ld\n", busy_writes, (int)busy_hits, busy_bad, total);
    return alarm && spin && busy && term && guard && ro && efault && nx && rx && wx && unmapped && forked && threads100 && seen && renamed && unlinked && big ? 0 : 1;
}

static int child(int argc, char **argv) {
    if (strcmp(argv[1], "child-out") == 0) { printf("child-out pid=%d ppid=%d arg=%s\n", getpid(), getppid(), argc > 2 ? argv[2] : "-"); return 7; }
    if (strcmp(argv[1], "child-in") == 0) {
        char b[64] = {0};
        size_t got = 0;
        ssize_t n;
        while ((n = read(0, b + got, sizeof b - 1 - got)) > 0) got += n;
        printf("child-in got=%s\n", b);
        return strcmp(b, "abc") == 0 ? 0 : 1;
    }
    if (strcmp(argv[1], "child-fd") == 0) return fcntl(atoi(argv[2]), F_GETFD) == -1 && errno == EBADF ? 0 : 1;
    if (strcmp(argv[1], "child-spin") == 0) { volatile unsigned long n = 0; for (;;) n++; }
    if (strcmp(argv[1], "child-wait") == 0) { for (;;) { struct timespec ts = {0, 50000000}; nanosleep(&ts, NULL); } }
    if (strcmp(argv[1], "child-exit") == 0) { printf("exec'd pid=%d\n", getpid()); return atoi(argv[2]); }
    return 99;
}

int main(int argc, char **argv) {
    if (argc > 1 && strncmp(argv[1], "child-", 6) == 0) return child(argc, argv);
    if (argc > 1 && strcmp(argv[1], "spawn") == 0) return spawn_test();
    if (argc > 1 && strcmp(argv[1], "fork") == 0) return fork_test();
    if (argc > 1 && strcmp(argv[1], "cow") == 0) return cow_test();
    if (argc > 2 && strcmp(argv[1], "cow-exec") == 0) return cow_exec(atoi(argv[2]));
    if (argc > 1 && strcmp(argv[1], "uring") == 0) return uring_test();
    if (argc > 1 && strcmp(argv[1], "uring2") == 0) return uring2_test();
    if (argc > 1 && strcmp(argv[1], "exec") == 0) {
        printf("before exec\n");
        fflush(stdout);
        char *av[] = {"/bin/lxtest", "child-exit", "9", NULL};
        execve(av[0], av, environ);
        printf("execve failed errno=%d\n", errno);
        return 1;
    }
    if (argc > 1 && strcmp(argv[1], "signals") == 0) return signals();
    if (argc > 1 && strcmp(argv[1], "limits") == 0) return limits();
    if (argc > 1 && strcmp(argv[1], "abort") == 0) { printf("aborting\n"); fflush(stdout); abort(); }
    if (argc > 1 && strcmp(argv[1], "threads") == 0) return threads();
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
