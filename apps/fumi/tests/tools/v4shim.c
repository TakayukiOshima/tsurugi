// テスト専用：IPv6 が無効なカーネル（ipv6.disable=1）で msquic の
// デュアルスタック AF_INET6 ソケットを AF_INET に置き換える LD_PRELOAD シム。
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <netinet/in.h>
#include <netinet/udp.h>
#include <string.h>
#include <sys/socket.h>
#include <stdlib.h>

static unsigned char fake[65536];
#define REAL(name) static __typeof__(name) *real_##name; if (!real_##name) real_##name = dlsym(RTLD_NEXT, #name)

// 置き換えたソケットには SO_PRIORITY = 5 の印を付ける。wine の wineserver は fd を複製して使うため、
// fd の番号だけでは置き換えたソケットか分からない（複製した fd でも同じソケットの印は見える）
#define FAKE_MARK 5
static int is_fake(int fd) {
    if (fd < 0) return 0;
    if (fd < 65536 && fake[fd]) return 1;
    int v = 0; socklen_t l = sizeof v;
    return getsockopt(fd, SOL_SOCKET, SO_PRIORITY, &v, &l) == 0 && v == FAKE_MARK;
}

int socket(int domain, int type, int protocol) {
    REAL(socket);
    if (domain == AF_INET6) {
        int fd = real_socket(AF_INET, type, protocol);
        if (fd >= 0 && fd < 65536) fake[fd] = 1;
        if (fd >= 0) { int m = FAKE_MARK; setsockopt(fd, SOL_SOCKET, SO_PRIORITY, &m, sizeof m); }
        return fd;
    }
    int fd = real_socket(domain, type, protocol);
    if (fd >= 0 && fd < 65536) fake[fd] = 0;
    return fd;
}

static void to4(const struct sockaddr *in, socklen_t len, struct sockaddr_in *out) {
    memset(out, 0, sizeof *out);
    out->sin_family = AF_INET;
    if (in->sa_family == AF_INET6 && len >= sizeof(struct sockaddr_in6)) {
        const struct sockaddr_in6 *a = (const void *)in;
        out->sin_port = a->sin6_port;
        if (IN6_IS_ADDR_V4MAPPED(&a->sin6_addr)) memcpy(&out->sin_addr, &a->sin6_addr.s6_addr[12], 4);
        else if (IN6_IS_ADDR_UNSPECIFIED(&a->sin6_addr)) out->sin_addr.s_addr = 0;
        else out->sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    } else if (in->sa_family == AF_INET) {
        memcpy(out, in, sizeof *out);
    }
}
static void to6(const struct sockaddr_in *in, struct sockaddr_in6 *out) {
    memset(out, 0, sizeof *out);
    out->sin6_family = AF_INET6;
    out->sin6_port = in->sin_port;
    out->sin6_addr.s6_addr[10] = 0xff; out->sin6_addr.s6_addr[11] = 0xff;
    memcpy(&out->sin6_addr.s6_addr[12], &in->sin_addr, 4);
}

int setsockopt(int fd, int level, int opt, const void *val, socklen_t len) {
    REAL(setsockopt);
    if (is_fake(fd) && level == IPPROTO_IPV6) {
        int on = 1;
        switch (opt) {
        case IPV6_RECVPKTINFO: return real_setsockopt(fd, IPPROTO_IP, IP_PKTINFO, &on, sizeof on);
        case IPV6_RECVTCLASS: return real_setsockopt(fd, IPPROTO_IP, IP_RECVTOS, &on, sizeof on);
        case IPV6_RECVHOPLIMIT: return real_setsockopt(fd, IPPROTO_IP, IP_RECVTTL, &on, sizeof on);
        default: return 0;
        }
    }
    return real_setsockopt(fd, level, opt, val, len);
}

int bind(int fd, const struct sockaddr *a, socklen_t len) {
    REAL(bind);
    if (is_fake(fd)) { struct sockaddr_in s; to4(a, len, &s); return real_bind(fd, (void *)&s, sizeof s); }
    return real_bind(fd, a, len);
}
int connect(int fd, const struct sockaddr *a, socklen_t len) {
    REAL(connect);
    if (is_fake(fd)) { struct sockaddr_in s; to4(a, len, &s); return real_connect(fd, (void *)&s, sizeof s); }
    return real_connect(fd, a, len);
}
int getsockname(int fd, struct sockaddr *a, socklen_t *len) {
    REAL(getsockname);
    if (is_fake(fd)) {
        struct sockaddr_in s; socklen_t l = sizeof s;
        int r = real_getsockname(fd, (void *)&s, &l);
        if (r == 0) { struct sockaddr_in6 o; to6(&s, &o); memcpy(a, &o, *len < sizeof o ? *len : sizeof o); *len = sizeof o; }
        return r;
    }
    return real_getsockname(fd, a, len);
}

// 送信：宛先と補助データを IPv4 に変換する
struct conv { struct sockaddr_in name; char ctl[256]; };
static void conv_send(const struct msghdr *in, struct msghdr *out, struct conv *c) {
    *out = *in;
    if (in->msg_name) { to4(in->msg_name, in->msg_namelen, &c->name); out->msg_name = &c->name; out->msg_namelen = sizeof c->name; }
    size_t used = 0;
    struct cmsghdr *src;
    for (src = CMSG_FIRSTHDR(in); src; src = CMSG_NXTHDR((struct msghdr *)in, src)) {
        struct cmsghdr *dst = (struct cmsghdr *)(c->ctl + used);
        if (src->cmsg_level == IPPROTO_IPV6 && src->cmsg_type == IPV6_TCLASS) {
            dst->cmsg_level = IPPROTO_IP; dst->cmsg_type = IP_TOS; dst->cmsg_len = CMSG_LEN(sizeof(int));
            memcpy(CMSG_DATA(dst), CMSG_DATA(src), sizeof(int)); used += CMSG_SPACE(sizeof(int));
        } else if (src->cmsg_level == IPPROTO_IPV6 && src->cmsg_type == IPV6_PKTINFO) {
            struct in6_pktinfo p6; memcpy(&p6, CMSG_DATA(src), sizeof p6);
            struct in_pktinfo p4; memset(&p4, 0, sizeof p4);
            p4.ipi_ifindex = p6.ipi6_ifindex; memcpy(&p4.ipi_spec_dst, &p6.ipi6_addr.s6_addr[12], 4);
            dst->cmsg_level = IPPROTO_IP; dst->cmsg_type = IP_PKTINFO; dst->cmsg_len = CMSG_LEN(sizeof p4);
            memcpy(CMSG_DATA(dst), &p4, sizeof p4); used += CMSG_SPACE(sizeof p4);
        } else {
            size_t n = CMSG_SPACE(src->cmsg_len - CMSG_LEN(0));
            memcpy(dst, src, src->cmsg_len); used += n;
        }
    }
    out->msg_control = used ? c->ctl : NULL; out->msg_controllen = used;
}
ssize_t sendmsg(int fd, const struct msghdr *m, int flags) {
    REAL(sendmsg);
    if (!is_fake(fd)) return real_sendmsg(fd, m, flags);
    struct msghdr o; struct conv c; conv_send(m, &o, &c);
    return real_sendmsg(fd, &o, flags);
}
int sendmmsg(int fd, struct mmsghdr *v, unsigned int n, int flags) {
    REAL(sendmmsg);
    if (!is_fake(fd)) return real_sendmmsg(fd, v, n, flags);
    struct mmsghdr *o = calloc(n, sizeof *o); struct conv *c = calloc(n, sizeof *c);
    for (unsigned i = 0; i < n; i++) conv_send(&v[i].msg_hdr, &o[i].msg_hdr, &c[i]);
    int r = real_sendmmsg(fd, o, n, flags);
    int saved = errno;
    for (int i = 0; i < r; i++) v[i].msg_len = o[i].msg_len;
    free(o); free(c);
    errno = saved;
    return r;
}

// 受信：送信元と補助データを IPv6（v4 射影）の形に戻す
static void conv_recv(struct msghdr *m, struct sockaddr_in *name, char *ctl, size_t ctllen) {
    if (m->msg_name) { struct sockaddr_in6 o; to6(name, &o); memcpy(m->msg_name, &o, sizeof o); m->msg_namelen = sizeof o; }
    struct msghdr tmp; memset(&tmp, 0, sizeof tmp); tmp.msg_control = ctl; tmp.msg_controllen = ctllen;
    char *out = m->msg_control; size_t cap = m->msg_controllen, used = 0;
    for (struct cmsghdr *src = CMSG_FIRSTHDR(&tmp); src; src = CMSG_NXTHDR(&tmp, src)) {
        struct cmsghdr *dst = (struct cmsghdr *)(out + used);
        if (src->cmsg_level == IPPROTO_IP && src->cmsg_type == IP_PKTINFO) {
            struct in_pktinfo p4; memcpy(&p4, CMSG_DATA(src), sizeof p4);
            struct in6_pktinfo p6; memset(&p6, 0, sizeof p6);
            p6.ipi6_ifindex = p4.ipi_ifindex; p6.ipi6_addr.s6_addr[10] = 0xff; p6.ipi6_addr.s6_addr[11] = 0xff;
            memcpy(&p6.ipi6_addr.s6_addr[12], &p4.ipi_addr, 4);
            if (used + CMSG_SPACE(sizeof p6) > cap) break;
            dst->cmsg_level = IPPROTO_IPV6; dst->cmsg_type = IPV6_PKTINFO; dst->cmsg_len = CMSG_LEN(sizeof p6);
            memcpy(CMSG_DATA(dst), &p6, sizeof p6); used += CMSG_SPACE(sizeof p6);
        } else {
            size_t n = CMSG_SPACE(src->cmsg_len - CMSG_LEN(0));
            if (used + n > cap) break;
            memcpy(dst, src, src->cmsg_len); used += n;
        }
    }
    m->msg_controllen = used;
}
ssize_t recvmsg(int fd, struct msghdr *m, int flags) {
    REAL(recvmsg);
    if (!is_fake(fd)) return real_recvmsg(fd, m, flags);
    struct sockaddr_in name; char ctl[512]; struct msghdr o = *m;
    o.msg_name = m->msg_name ? &name : NULL; o.msg_namelen = sizeof name; o.msg_control = ctl; o.msg_controllen = sizeof ctl;
    ssize_t r = real_recvmsg(fd, &o, flags);
    int saved = errno;
    if (r >= 0) { m->msg_flags = o.msg_flags; conv_recv(m, &name, ctl, o.msg_controllen); }
    errno = saved;
    return r;
}
int recvmmsg(int fd, struct mmsghdr *v, unsigned int n, int flags, struct timespec *t) {
    REAL(recvmmsg);
    if (!is_fake(fd)) return real_recvmmsg(fd, v, n, flags, t);
    struct mmsghdr *o = calloc(n, sizeof *o); struct sockaddr_in *names = calloc(n, sizeof *names); char *ctl = calloc(n, 512);
    for (unsigned i = 0; i < n; i++) {
        o[i].msg_hdr = v[i].msg_hdr; o[i].msg_hdr.msg_name = v[i].msg_hdr.msg_name ? &names[i] : NULL;
        o[i].msg_hdr.msg_namelen = sizeof names[i]; o[i].msg_hdr.msg_control = ctl + 512 * i; o[i].msg_hdr.msg_controllen = 512;
    }
    int r = real_recvmmsg(fd, o, n, flags, t);
    int saved = errno;
    for (int i = 0; i < r; i++) {
        v[i].msg_len = o[i].msg_len; v[i].msg_hdr.msg_flags = o[i].msg_hdr.msg_flags;
        conv_recv(&v[i].msg_hdr, &names[i], ctl + 512 * i, o[i].msg_hdr.msg_controllen);
    }
    free(o); free(names); free(ctl);
    errno = saved;
    return r;
}
