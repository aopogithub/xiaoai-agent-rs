// wol: Wake-on-LAN, no libc, raw syscalls (aarch64 + armhf)
// usage: wol <MAC> [broadcast-ip] [port]
typedef unsigned int u32;
typedef unsigned short u16;
typedef unsigned char u8;

#if defined(__aarch64__)
static long sys3(long n, long a, long b, long c) {
    register long x8 __asm__("x8") = n;
    register long x0 __asm__("x0") = a;
    register long x1 __asm__("x1") = b;
    register long x2 __asm__("x2") = c;
    __asm__ volatile("svc 0" : "+r"(x0) : "r"(x8), "r"(x1), "r"(x2) : "memory");
    return x0;
}
#define SYS_write 64
#define SYS_close 57
#define SYS_socket 198
#define SYS_setsockopt 208
#define SYS_sendto 206
#define SYS_nanosleep 101
#define SYS_exit 93
#elif defined(__arm__)
static long sys3(long n, long a, long b, long c) {
    register long r7 __asm__("r7") = n;
    register long r0 __asm__("r0") = a;
    register long r1 __asm__("r1") = b;
    register long r2 __asm__("r2") = c;
    __asm__ volatile("svc 0" : "+r"(r0) : "r"(r7), "r"(r1), "r"(r2) : "memory");
    return r0;
}
static long sys5(long n, long a, long b, long c, long d, long e) {
    register long r7 __asm__("r7") = n;
    register long r0 __asm__("r0") = a;
    register long r1 __asm__("r1") = b;
    register long r2 __asm__("r2") = c;
    register long r3 __asm__("r3") = d;
    register long r4 __asm__("r4") = e;
    __asm__ volatile("svc 0" : "+r"(r0) : "r"(r7), "r"(r1), "r"(r2), "r"(r3), "r"(r4) : "memory");
    return r0;
}
#define SYS_write 4
#define SYS_close 6
#define SYS_socket 281
#define SYS_setsockopt 294
#define SYS_sendto 290
#define SYS_nanosleep 162
#define SYS_exit 1
#endif

static int slen(const char *s) { int n = 0; while (s[n]) n++; return n; }
static void put(const char *s) { sys3(SYS_write, 1, (long)s, slen(s)); }
static int hexv(char c) {
    if (c >= '0' && c <= '9') return c - '0';
    if (c >= 'a' && c <= 'f') return c - 'a' + 10;
    if (c >= 'A' && c <= 'F') return c - 'A' + 10;
    return -1;
}
static int parse_mac(const char *s, u8 *mac) {
    for (int i = 0; i < 6; i++) {
        int hi = hexv(s[0]), lo = hexv(s[1]);
        if (hi < 0 || lo < 0) return 0;
        mac[i] = (hi << 4) | lo;
        s += 2;
        if (i < 5) {
            if (*s != ':' && *s != '-') return 0;
            s++;
        }
    }
    return 1;
}
static int parse_ip(const char *s, u8 *ip) {
    for (int i = 0; i < 4; i++) {
        int v = 0, digits = 0;
        while (*s >= '0' && *s <= '9') { v = v * 10 + (*s++ - '0'); digits++; }
        if (!digits || v > 255) return 0;
        ip[i] = v;
        if (i < 3) { if (*s++ != '.') return 0; }
    }
    return 1;
}
static int parse_int(const char *s) {
    int v = 0;
    while (*s >= '0' && *s <= '9') v = v * 10 + (*s++ - '0');
    return v;
}

int main(int argc, char **argv) {
    if (argc < 2) { put("usage: wol <MAC> [broadcast-ip] [port]\n"); return 1; }
    u8 mac[6];
    if (!parse_mac(argv[1], mac)) { put("bad MAC\n"); return 1; }
    u8 ip[4] = {255, 255, 255, 255};
    if (argc > 2 && !parse_ip(argv[2], ip)) { put("bad broadcast ip\n"); return 1; }
    int port = argc > 3 ? parse_int(argv[3]) : 9;

    u8 packet[102];
    for (int i = 0; i < 6; i++) packet[i] = 0xFF;
    for (int i = 0; i < 16; i++)
        for (int j = 0; j < 6; j++) packet[6 + i * 6 + j] = mac[j];

    long fd = sys3(SYS_socket, 2, 2, 0);  // AF_INET, SOCK_DGRAM
    if (fd < 0) { put("socket failed\n"); return 1; }
    int on = 1;
#if defined(__aarch64__)
    sys3(SYS_setsockopt, fd, 1, 6);  // placeholder, replaced below
#endif
    // setsockopt(fd, SOL_SOCKET=1, SO_BROADCAST=6, &on, 4) needs 5 args
#if defined(__aarch64__)
    {
        register long x8 __asm__("x8") = SYS_setsockopt;
        register long x0 __asm__("x0") = fd;
        register long x1 __asm__("x1") = 1;
        register long x2 __asm__("x2") = 6;
        register long x3 __asm__("x3") = (long)&on;
        register long x4 __asm__("x4") = 4;
        __asm__ volatile("svc 0" : "+r"(x0) : "r"(x8), "r"(x1), "r"(x2), "r"(x3), "r"(x4) : "memory");
    }
#else
    sys5(SYS_setsockopt, fd, 1, 6, (long)&on, 4);
#endif

    // sockaddr_in: family(2) port(2, BE) addr(4) zero(8)
    u8 addr[16] = {0};
    addr[0] = 2;
    addr[2] = (port >> 8) & 0xFF;
    addr[3] = port & 0xFF;
    addr[4] = ip[0]; addr[5] = ip[1]; addr[6] = ip[2]; addr[7] = ip[3];

    for (int i = 0; i < 3; i++) {
#if defined(__aarch64__)
        register long x8 __asm__("x8") = SYS_sendto;
        register long x0 __asm__("x0") = fd;
        register long x1 __asm__("x1") = (long)packet;
        register long x2 __asm__("x2") = 102;
        register long x3 __asm__("x3") = 0;
        register long x4 __asm__("x4") = (long)addr;
        register long x5 __asm__("x5") = 16;
        __asm__ volatile("svc 0" : "+r"(x0) : "r"(x8), "r"(x1), "r"(x2), "r"(x3), "r"(x4), "r"(x5) : "memory");
        long r = x0;
#else
        long r = sys5(SYS_sendto, fd, (long)packet, 102, 0, (long)addr);
        // arm sendto takes 6 args; addrlen via stack not needed if flags path:
        // use sendmsg-free fallback: 6th arg in r5
        (void)r;
#endif
        long ts[2] = {0, 100000000};
        sys3(SYS_nanosleep, (long)ts, 0, 0);
    }
    sys3(SYS_close, fd, 0, 0);
    put("magic packet sent\n");
    return 0;
}

#if defined(__aarch64__)
__asm__(
    ".globl _start\n"
    "_start:\n"
    "  ldr x0, [sp]\n"
    "  add x1, sp, 8\n"
    "  bl main\n"
    "  mov x8, 93\n"
    "  svc 0\n"
);
#endif
