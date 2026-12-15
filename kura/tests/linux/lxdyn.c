// Linux 互換レイヤ（FR-25）の動的リンクの試験用プログラム。gcc -O2 でビルドし（-static なし）、ld.so と libc.so.6 で動かす。
// printf・malloc・TLS（errno）・dlopen した libm.so.6 の関数・RELRO（書けないこと）を試す。fork も試す
#include <dlfcn.h>
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

static __thread int tls_value = 5;

int main(int argc, char **argv) {
    char *p = malloc(100000);
    memset(p, 'a', 100000);
    int heap = p[99999] == 'a';
    errno = 0;
    int tls = tls_value == 5 && close(-1) == -1 && errno == EBADF;
    void *m = dlopen("libm.so.6", RTLD_NOW);
    double (*cosf_)(double) = m ? (double (*)(double))dlsym(m, "cos") : NULL;
    int dl = cosf_ != NULL && cosf_(0.0) == 1.0;
    if (!dl) printf("dlopen: %s\n", dlerror());
    fflush(stdout);
    pid_t c = fork();
    if (c == 0) { printf("dyn child\n"); exit(4); }
    int st = 0;
    int fk = c > 0 && waitpid(c, &st, 0) == c && WIFEXITED(st) && WEXITSTATUS(st) == 4;
    printf("dyn: args=%d heap=%d tls=%d dlopen=%d fork=%d\n", argc, heap, tls, dl, fk);
    return heap && tls && dl && fk ? 0 : 1;
}
