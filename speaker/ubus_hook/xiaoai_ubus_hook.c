#define RTLD_NEXT ((void *)-1L)

#define O_RDONLY 0
#define O_WRONLY 1
#define O_CREAT 0100
#define O_APPEND 02000
#define O_CLOEXEC 02000000

#define BLOB_ATTR_ID_MASK 0x7f000000u
#define BLOB_ATTR_LEN_MASK 0x00ffffffu
#define BLOB_ATTR_EXTENDED 0x80000000u

#define BLOBMSG_TYPE_ARRAY 1
#define BLOBMSG_TYPE_TABLE 2
#define BLOBMSG_TYPE_STRING 3
#define BLOBMSG_TYPE_INT64 4
#define BLOBMSG_TYPE_INT32 5
#define BLOBMSG_TYPE_INT16 6
#define BLOBMSG_TYPE_INT8 7
#define BLOBMSG_TYPE_DOUBLE 8

#define MAX_OBJECTS 64
#define MAX_LOG_LINES 20000
#define MAX_SENDTO_LINES 5000
#define MAX_IO_LINES 5000
#define MAX_TTS_SUPPRESS_LOGS 16
#define MAX_INSTRUCTION_LOGS 32
#define MAX_FIELDS 1400
#define MAX_LINE 2048
#define MAX_INSTRUCTION_SCAN 262144
#define MAX_USER_DIALOGS 64
#define MAX_DIALOG_ID 64
#define CALL_LOG_PATH "/tmp/hook_calls.log"
#define AGENT_TTS_MARKER "/tmp/xiaodu_agent_tts"
#define ALLOW_DIALOG_MARKER "/tmp/xiaodu_allow_dialog"
#define INSTRUCTION_BUILD_SYMBOL \
    "_ZN4aivs11Instruction5buildERKNSt7__cxx1112basic_stringIcSt11char_traitsIcESaIcEEERSt10shared_ptrIS0_E"

typedef unsigned char u8;
typedef unsigned short u16;
typedef unsigned int u32;
typedef signed int s32;
typedef unsigned long usize;
typedef long ssize;

struct timeval {
    long tv_sec;
    long tv_usec;
};

struct blob_attr {
    u32 id_len;
    u8 data[];
} __attribute__((packed));

typedef int (*ubus_invoke_fd_fn)(void *ctx, u32 obj, const char *method,
                                 struct blob_attr *msg, void *cb, void *priv,
                                 int timeout, int fd);
typedef int (*ubus_lookup_id_fn)(void *ctx, const char *path, u32 *id);
typedef int (*system_fn)(const char *command);
typedef void *(*popen_fn)(const char *command, const char *type);
typedef ssize (*sendto_fn)(int fd, const void *buf, usize len, int flags,
                           const void *addr, unsigned int addrlen);
typedef ssize (*write_fn)(int fd, const void *buf, usize count);
typedef u32 (*fwrite_fn)(const void *ptr, u32 size, u32 nmemb,
                         void *stream);
typedef int (*fileno_fn)(void *stream);
typedef int (*instruction_build_fn)(const void *json, void *out);

extern void *dlsym(void *handle, const char *symbol);
extern int open(const char *path, int flags, ...);
extern ssize read(int fd, void *buf, usize count);
extern int close(int fd);
extern long lseek(int fd, long offset, int whence);
extern int *__errno_location(void);
extern ssize write(int fd, const void *buf, usize count);
extern u32 fwrite(const void *ptr, u32 size, u32 nmemb, void *stream);
extern ssize readlink(const char *path, char *buf, usize bufsiz);
extern int gettimeofday(struct timeval *tv, void *tz);
extern int getpid(void);
extern char *getenv(const char *name);
extern long syscall(long number, ...);
extern int getsockname(int fd, void *addr, unsigned int *addrlen);
extern void *malloc(unsigned int size);
extern void free(void *ptr);

static ubus_invoke_fd_fn real_ubus_invoke_fd;
static ubus_lookup_id_fn real_ubus_lookup_id;
static system_fn real_system;
static popen_fn real_popen;
static sendto_fn real_sendto;
static write_fn real_write;
static fwrite_fn real_fwrite;
static fileno_fn real_fileno;
static instruction_build_fn real_instruction_build;

static int target_process;
static int log_sendto;
static int log_io;
static int observe_mode;
static int log_fd = -1;
static int call_log_fd = -1;
static u32 log_count;
static u32 sendto_count;
static u32 io_count;
static u32 tts_suppress_count;
static u32 instruction_log_count;
static volatile int init_lock;
static volatile int initialized;
static volatile int object_lock;
static volatile int log_lock;
static volatile int call_log_lock;
static volatile int resolving_write;
static volatile int dialog_lock;

struct object_entry {
    u32 id;
    char name[64];
};

static struct object_entry objects[MAX_OBJECTS];
static int object_count;

struct dialog_entry {
    char id[MAX_DIALOG_ID];
    u32 len;
};

static struct dialog_entry user_dialogs[MAX_USER_DIALOGS];
static u32 user_dialog_count;
static u32 user_dialog_next;

static void spin_lock(volatile int *lock)
{
    while (__atomic_test_and_set(lock, __ATOMIC_ACQUIRE)) {
    }
}

static void spin_unlock(volatile int *lock)
{
    __atomic_clear(lock, __ATOMIC_RELEASE);
}

static usize c_strlen(const char *s)
{
    usize n = 0;
    if (!s)
        return 0;
    while (s[n])
        n++;
    return n;
}

static int ends_with(const char *s, const char *suffix)
{
    usize slen = c_strlen(s);
    usize suflen = c_strlen(suffix);
    if (slen < suflen)
        return 0;
    return __builtin_memcmp(s + slen - suflen, suffix, suflen) == 0;
}

static int starts_with(const char *s, const char *prefix)
{
    if (!s || !prefix)
        return 0;
    while (*prefix) {
        if (*s != *prefix)
            return 0;
        s++;
        prefix++;
    }
    return 1;
}

static int c_streq(const char *a, const char *b)
{
    if (!a || !b)
        return 0;
    while (*a && *b) {
        if (*a != *b)
            return 0;
        a++;
        b++;
    }
    return *a == *b;
}

static int is_tts_write_path(const char *path)
{
    if (!path)
        return 0;
    return c_streq(path, "/tmp/tts") || starts_with(path, "/tmp/tts/");
}

static ssize read_marker_file(const char *path, char *buf, u32 cap)
{
    int fd;
    ssize n;

    fd = open(path, O_RDONLY | O_CLOEXEC);
    if (fd < 0)
        return 0;
    n = read(fd, buf, cap);
    close(fd);
    if (n <= 0 || n >= (ssize)cap)
        return 0;
    return n;
}

static int is_agent_tts_path(const char *path)
{
    char marker[256];
    ssize n;
    usize len;

    if (!path)
        return 0;
    n = read_marker_file(AGENT_TTS_MARKER, marker, sizeof(marker));
    if (n <= 0)
        return 0;
    len = c_strlen(path);
    if ((usize)n != len)
        return 0;
    return __builtin_memcmp(path, marker, len) == 0;
}

static int is_seekable_fd(int fd)
{
    int saved_errno = *__errno_location();
    long pos = lseek(fd, 0, 1);
    *__errno_location() = saved_errno;
    return pos >= 0;
}

static int is_allowed_dialog(const char *dialog, u32 dialog_len)
{
    char marker[256];
    ssize n;

    if (!dialog || dialog_len == 0)
        return 0;
    n = read_marker_file(ALLOW_DIALOG_MARKER, marker, sizeof(marker));
    if (n <= 0 || (u32)n != dialog_len)
        return 0;
    return __builtin_memcmp(dialog, marker, dialog_len) == 0;
}

static int is_allowed_tts_dialog_path(const char *path)
{
    static const char prefix[] = "/tmp/tts/tts_";
    const char *start;
    const char *p;
    const char *last_us = 0;
    const char *prev_us = 0;

    if (!path || !starts_with(path, prefix))
        return 0;
    start = path + sizeof(prefix) - 1;
    for (p = start; *p; p++) {
        if (*p == '_') {
            prev_us = last_us;
            last_us = p;
        }
    }
    if (!prev_us || prev_us <= start)
        return 0;
    return is_allowed_dialog(start, (u32)(prev_us - start));
}

static int str_eq_lit(const char *s, u32 len, const char *lit)
{
    u32 i = 0;

    if (!s || !lit)
        return 0;
    while (lit[i]) {
        if (i >= len || s[i] != lit[i])
            return 0;
        i++;
    }
    return i == len;
}

static void remember_user_dialog(const char *dialog, u32 len)
{
    u32 i;

    if (!dialog || len == 0 || len >= MAX_DIALOG_ID)
        return;
    spin_lock(&dialog_lock);
    for (i = 0; i < user_dialog_count; i++) {
        if (user_dialogs[i].len == len &&
            __builtin_memcmp(user_dialogs[i].id, dialog, len) == 0) {
            spin_unlock(&dialog_lock);
            return;
        }
    }
    i = user_dialog_next;
    __builtin_memcpy(user_dialogs[i].id, dialog, len);
    user_dialogs[i].id[len] = 0;
    user_dialogs[i].len = len;
    user_dialog_next = (i + 1) % MAX_USER_DIALOGS;
    if (user_dialog_count < MAX_USER_DIALOGS)
        user_dialog_count++;
    spin_unlock(&dialog_lock);
}

static int is_user_dialog(const char *dialog, u32 len)
{
    u32 i;
    int found = 0;

    if (!dialog || len == 0)
        return 0;
    spin_lock(&dialog_lock);
    for (i = 0; i < user_dialog_count; i++) {
        if (user_dialogs[i].len == len &&
            __builtin_memcmp(user_dialogs[i].id, dialog, len) == 0) {
            found = 1;
            break;
        }
    }
    spin_unlock(&dialog_lock);
    return found;
}

static void json_skip_ws(const char *s, u32 len, u32 *pos)
{
    while (*pos < len) {
        char c = s[*pos];
        if (c == ' ' || c == '\t' || c == '\n' || c == '\r')
            (*pos)++;
        else
            break;
    }
}

static int json_decode_string(const char *s, u32 len, u32 *pos,
                              char *out, u32 cap, u32 *out_len)
{
    u32 p = *pos;
    u32 n = 0;

    if (!s || p >= len || s[p] != '"')
        return 0;
    p++;
    while (p < len) {
        unsigned char c = (unsigned char)s[p++];
        if (c == '"') {
            if (out && cap > 0)
                out[n < cap ? n : cap - 1] = 0;
            if (out_len)
                *out_len = n;
            *pos = p;
            return 1;
        }
        if (c == '\\') {
            unsigned char e;
            if (p >= len)
                return 0;
            e = (unsigned char)s[p++];
            if (e == '"' || e == '\\' || e == '/') {
                c = e;
            } else if (e == 'b') {
                c = '\b';
            } else if (e == 'f') {
                c = '\f';
            } else if (e == 'n') {
                c = '\n';
            } else if (e == 'r') {
                c = '\r';
            } else if (e == 't') {
                c = '\t';
            } else if (e == 'u') {
                u32 cp = 0;
                int i;
                if (p + 4 > len)
                    return 0;
                for (i = 0; i < 4; i++) {
                    char h = s[p++];
                    cp <<= 4;
                    if (h >= '0' && h <= '9')
                        cp |= (u32)(h - '0');
                    else if (h >= 'a' && h <= 'f')
                        cp |= (u32)(h - 'a' + 10);
                    else if (h >= 'A' && h <= 'F')
                        cp |= (u32)(h - 'A' + 10);
                    else
                        return 0;
                }
                c = cp < 0x80 ? (unsigned char)cp : '?';
            } else {
                return 0;
            }
        }
        if (out && n < cap)
            out[n] = (char)c;
        n++;
    }
    return 0;
}

static int json_skip_value(const char *s, u32 len, u32 *pos, int depth)
{
    u32 p = *pos;
    char c;

    if (depth > 16)
        return 0;
    json_skip_ws(s, len, &p);
    if (p >= len)
        return 0;
    c = s[p];
    if (c == '"') {
        if (!json_decode_string(s, len, &p, 0, 0, 0))
            return 0;
    } else if (c == '{') {
        p++;
        json_skip_ws(s, len, &p);
        if (p < len && s[p] == '}') {
            p++;
        } else {
            for (;;) {
                json_skip_ws(s, len, &p);
                if (!json_decode_string(s, len, &p, 0, 0, 0))
                    return 0;
                json_skip_ws(s, len, &p);
                if (p >= len || s[p] != ':')
                    return 0;
                p++;
                if (!json_skip_value(s, len, &p, depth + 1))
                    return 0;
                json_skip_ws(s, len, &p);
                if (p >= len)
                    return 0;
                if (s[p] == ',') {
                    p++;
                    continue;
                }
                if (s[p] == '}') {
                    p++;
                    break;
                }
                return 0;
            }
        }
    } else if (c == '[') {
        p++;
        json_skip_ws(s, len, &p);
        if (p < len && s[p] == ']') {
            p++;
        } else {
            for (;;) {
                if (!json_skip_value(s, len, &p, depth + 1))
                    return 0;
                json_skip_ws(s, len, &p);
                if (p >= len)
                    return 0;
                if (s[p] == ',') {
                    p++;
                    continue;
                }
                if (s[p] == ']') {
                    p++;
                    break;
                }
                return 0;
            }
        }
    } else if (c == 't' || c == 'f' || c == 'n') {
        if (c == 't' && p + 4 <= len &&
            __builtin_memcmp(s + p, "true", 4) == 0) {
            p += 4;
        } else if (c == 'f' && p + 5 <= len &&
                   __builtin_memcmp(s + p, "false", 5) == 0) {
            p += 5;
        } else if (c == 'n' && p + 4 <= len &&
                   __builtin_memcmp(s + p, "null", 4) == 0) {
            p += 4;
        } else {
            return 0;
        }
    } else {
        u32 start = p;
        while (p < len) {
            c = s[p];
            if (c == ',' || c == '}' || c == ']' || c == ' ' ||
                c == '\t' || c == '\n' || c == '\r')
                break;
            p++;
        }
        if (p == start)
            return 0;
    }
    *pos = p;
    return 1;
}

static int parse_header_object(const char *s, u32 len, u32 *pos,
                               char *ns, u32 ns_cap, u32 *ns_len,
                               char *name, u32 name_cap, u32 *name_len,
                               char *dialog, u32 dialog_cap, u32 *dialog_len)
{
    u32 p = *pos;
    char key[64];
    u32 key_len;

    json_skip_ws(s, len, &p);
    if (p >= len || s[p] != '{')
        return 0;
    p++;
    for (;;) {
        json_skip_ws(s, len, &p);
        if (p >= len)
            return 0;
        if (s[p] == '}') {
            *pos = p + 1;
            return 1;
        }
        if (!json_decode_string(s, len, &p, key, sizeof(key), &key_len))
            return 0;
        json_skip_ws(s, len, &p);
        if (p >= len || s[p] != ':')
            return 0;
        p++;
        json_skip_ws(s, len, &p);
        if (str_eq_lit(key, key_len, "namespace")) {
            if (!json_decode_string(s, len, &p, ns, ns_cap, ns_len))
                return 0;
        } else if (str_eq_lit(key, key_len, "name")) {
            if (!json_decode_string(s, len, &p, name, name_cap, name_len))
                return 0;
        } else if (str_eq_lit(key, key_len, "dialog_id")) {
            if (!json_decode_string(s, len, &p, dialog, dialog_cap,
                                    dialog_len))
                return 0;
        } else if (!json_skip_value(s, len, &p, 1)) {
            return 0;
        }
        json_skip_ws(s, len, &p);
        if (p >= len)
            return 0;
        if (s[p] == ',') {
            p++;
            continue;
        }
        if (s[p] == '}') {
            *pos = p + 1;
            return 1;
        }
        return 0;
    }
}

static int parse_instruction_header(const char *s, u32 len,
                                    char *ns, u32 ns_cap, u32 *ns_len,
                                    char *name, u32 name_cap, u32 *name_len,
                                    char *dialog, u32 dialog_cap,
                                    u32 *dialog_len)
{
    u32 p = 0;
    char key[64];
    u32 key_len;
    int found_header = 0;

    if (!s || len == 0)
        return 0;
    json_skip_ws(s, len, &p);
    if (p >= len || s[p] != '{')
        return 0;
    p++;
    for (;;) {
        json_skip_ws(s, len, &p);
        if (p >= len)
            return 0;
        if (s[p] == '}') {
            p++;
            break;
        }
        if (!json_decode_string(s, len, &p, key, sizeof(key), &key_len))
            return 0;
        json_skip_ws(s, len, &p);
        if (p >= len || s[p] != ':')
            return 0;
        p++;
        json_skip_ws(s, len, &p);
        if (str_eq_lit(key, key_len, "header")) {
            if (!parse_header_object(s, len, &p,
                                     ns, ns_cap, ns_len,
                                     name, name_cap, name_len,
                                     dialog, dialog_cap, dialog_len))
                return 0;
            found_header = 1;
        } else if (!json_skip_value(s, len, &p, 1)) {
            return 0;
        }
        json_skip_ws(s, len, &p);
        if (p >= len)
            return 0;
        if (s[p] == ',') {
            p++;
            continue;
        }
        if (s[p] == '}') {
            p++;
            break;
        }
        return 0;
    }
    return found_header;
}

static int should_suppress(const char *object_name, const char *method)
{
    if (observe_mode)
        return 0;
    if (!c_streq(object_name, "mediaplayer"))
        return 0;
    if (!starts_with(method, "player_play"))
        return 0;
    return 1;
}

static int is_target_process(void)
{
    char path[256];
    ssize n = readlink("/proc/self/exe", path, sizeof(path) - 1);
    if (n <= 0)
        return 0;
    path[n] = 0;
    return ends_with(path, "/mico_aivs_lab") || ends_with(path, "mico_aivs_lab");
}

static u16 read_be16(const u8 *p)
{
    return ((u16)p[0] << 8) | (u16)p[1];
}

static u32 read_be32(const u8 *p)
{
    return ((u32)p[0] << 24) | ((u32)p[1] << 16) |
           ((u32)p[2] << 8) | (u32)p[3];
}

static void append_char(char *out, u32 cap, u32 *pos, char c)
{
    if (*pos + 1 < cap) {
        out[*pos] = c;
        (*pos)++;
        out[*pos] = 0;
    }
}

static void append_str(char *out, u32 cap, u32 *pos, const char *s)
{
    if (!s)
        s = "<null>";
    while (*s)
        append_char(out, cap, pos, *s++);
}

static void append_u32_dec(char *out, u32 cap, u32 *pos, u32 value)
{
    char buf[12];
    int n = 0;
    if (value == 0) {
        append_char(out, cap, pos, '0');
        return;
    }
    while (value > 0 && n < (int)sizeof(buf)) {
        buf[n++] = (char)('0' + (value % 10));
        value /= 10;
    }
    while (n > 0)
        append_char(out, cap, pos, buf[--n]);
}

static void append_i32_dec(char *out, u32 cap, u32 *pos, s32 value)
{
    if (value < 0) {
        append_char(out, cap, pos, '-');
        append_u32_dec(out, cap, pos, (u32)(-(value + 1)) + 1u);
        return;
    }
    append_u32_dec(out, cap, pos, (u32)value);
}

static void append_hex_u32(char *out, u32 cap, u32 *pos, u32 value)
{
    static const char hex[] = "0123456789abcdef";
    int shift;
    for (shift = 28; shift >= 0; shift -= 4)
        append_char(out, cap, pos, hex[(value >> shift) & 0xf]);
}

static void append_escaped(char *out, u32 cap, u32 *pos, const char *s, u32 len)
{
    static const char hex[] = "0123456789abcdef";
    u32 i;
    for (i = 0; i < len && s[i]; i++) {
        unsigned char c = (unsigned char)s[i];
        if (c == '"' || c == '\\') {
            append_char(out, cap, pos, '\\');
            append_char(out, cap, pos, (char)c);
        } else if (c >= 0x20 && c != 0x7f) {
            append_char(out, cap, pos, (char)c);
        } else {
            append_str(out, cap, pos, "\\x");
            append_char(out, cap, pos, hex[c >> 4]);
            append_char(out, cap, pos, hex[c & 0xf]);
        }
    }
}

static void append_hex_preview(char *out, u32 cap, u32 *pos,
                               const void *buf, u32 len)
{
    static const char hex[] = "0123456789abcdef";
    const u8 *p = (const u8 *)buf;
    u32 i;
    if (!p)
        return;
    for (i = 0; i < len; i++) {
        append_char(out, cap, pos, hex[p[i] >> 4]);
        append_char(out, cap, pos, hex[p[i] & 0xf]);
    }
}

static void format_fd_path(int fd, char *out, u32 cap)
{
    char proc_path[64];
    u32 pos = 0;
    ssize n;

    append_str(proc_path, sizeof(proc_path), &pos, "/proc/self/fd/");
    append_i32_dec(proc_path, sizeof(proc_path), &pos, fd);
    n = readlink(proc_path, out, cap - 1);
    if (n > 0) {
        if (n >= (ssize)cap)
            n = (ssize)cap - 1;
        out[n] = 0;
        return;
    }
    pos = 0;
    append_str(out, cap, &pos, "?");
}

static int is_inet_socket(int fd)
{
    u8 addr[128];
    unsigned int len = sizeof(addr);
    u16 family;

    if (getsockname(fd, addr, &len) != 0 || len < 2)
        return 0;
    family = (u16)addr[0] | ((u16)addr[1] << 8);
    return family == 2 || family == 10;
}

static void append_sockaddr(char *out, u32 cap, u32 *pos,
                            const void *addr, unsigned int addrlen)
{
    const u8 *p = (const u8 *)addr;
    u16 family;
    u32 i;
    u32 n;

    if (!p || addrlen < 2) {
        append_str(out, cap, pos, "<null>");
        return;
    }
    family = (u16)p[0] | ((u16)p[1] << 8);
    if (family == 1) {
        append_str(out, cap, pos, "unix:");
        if (addrlen <= 2) {
            append_str(out, cap, pos, "<unnamed>");
            return;
        }
        n = addrlen - 2;
        if (n > 108)
            n = 108;
        if (p[2] == 0) {
            append_char(out, cap, pos, '@');
            for (i = 1; i < n && p[2 + i]; i++) {
                unsigned char c = p[2 + i];
                append_char(out, cap, pos, c >= 0x20 && c != 0x7f ? (char)c : '?');
            }
        } else {
            for (i = 0; i < n && p[2 + i]; i++) {
                unsigned char c = p[2 + i];
                if (c >= 0x20 && c != 0x7f) {
                    append_char(out, cap, pos, (char)c);
                } else {
                    static const char hex[] = "0123456789abcdef";
                    append_str(out, cap, pos, "\\x");
                    append_char(out, cap, pos, hex[c >> 4]);
                    append_char(out, cap, pos, hex[c & 0xf]);
                }
            }
        }
        return;
    }
    if (family == 2 && addrlen >= 8) {
        append_str(out, cap, pos, "inet:");
        append_u32_dec(out, cap, pos, p[4]);
        append_char(out, cap, pos, '.');
        append_u32_dec(out, cap, pos, p[5]);
        append_char(out, cap, pos, '.');
        append_u32_dec(out, cap, pos, p[6]);
        append_char(out, cap, pos, '.');
        append_u32_dec(out, cap, pos, p[7]);
        append_char(out, cap, pos, ':');
        append_u32_dec(out, cap, pos, read_be16(p + 2));
        return;
    }
    append_str(out, cap, pos, "family=");
    append_u32_dec(out, cap, pos, family);
}

static void decode_blob_list(const u8 *data, u32 len, char *out, u32 cap,
                             u32 *pos, int depth);

static void decode_blob_attr(const u8 *data, u32 raw_len, char *out, u32 cap,
                             u32 *pos, int depth)
{
    u32 id_len = read_be32(data);
    u32 type = (id_len & BLOB_ATTR_ID_MASK) >> 24;
    int extended = (id_len & BLOB_ATTR_EXTENDED) != 0;
    const u8 *payload = data + 4;
    u32 payload_len = raw_len - 4;
    const char *name = 0;
    u32 name_len = 0;
    const u8 *value = payload;
    u32 value_len = payload_len;

    if (extended) {
        u32 hdr_len;
        if (payload_len < 2)
            return;
        name_len = read_be16(payload);
        hdr_len = (2 + name_len + 1 + 3) & ~3u;
        if (hdr_len > payload_len)
            return;
        name = (const char *)(payload + 2);
        value = payload + hdr_len;
        value_len = payload_len - hdr_len;
    }

    if (name && name_len > 0) {
        append_escaped(out, cap, pos, name, name_len);
        append_char(out, cap, pos, '=');
    }

    switch (type) {
    case BLOBMSG_TYPE_ARRAY:
        append_char(out, cap, pos, '[');
        if (depth < 4)
            decode_blob_list(value, value_len, out, cap, pos, depth + 1);
        append_char(out, cap, pos, ']');
        break;
    case BLOBMSG_TYPE_TABLE:
        append_char(out, cap, pos, '{');
        if (depth < 4)
            decode_blob_list(value, value_len, out, cap, pos, depth + 1);
        append_char(out, cap, pos, '}');
        break;
    case BLOBMSG_TYPE_STRING:
        append_char(out, cap, pos, '"');
        append_escaped(out, cap, pos, (const char *)value, value_len);
        append_char(out, cap, pos, '"');
        break;
    case BLOBMSG_TYPE_INT64:
        if (value_len >= 8) {
            append_str(out, cap, pos, "0x");
            append_hex_u32(out, cap, pos, read_be32(value));
            append_hex_u32(out, cap, pos, read_be32(value + 4));
        } else {
            append_str(out, cap, pos, "<int64>");
        }
        break;
    case BLOBMSG_TYPE_INT32:
        if (value_len >= 4)
            append_i32_dec(out, cap, pos, (s32)read_be32(value));
        else
            append_str(out, cap, pos, "<int32>");
        break;
    case BLOBMSG_TYPE_INT16:
        if (value_len >= 2)
            append_i32_dec(out, cap, pos, (s32)(short)read_be16(value));
        else
            append_str(out, cap, pos, "<int16>");
        break;
    case BLOBMSG_TYPE_INT8:
        if (value_len >= 1)
            append_i32_dec(out, cap, pos, (s32)(signed char)value[0]);
        else
            append_str(out, cap, pos, "<int8>");
        break;
    case BLOBMSG_TYPE_DOUBLE:
        append_str(out, cap, pos, "<double>");
        break;
    default:
        append_str(out, cap, pos, "<type=");
        append_u32_dec(out, cap, pos, type);
        append_char(out, cap, pos, '>');
        break;
    }
}

static void decode_blob_list(const u8 *data, u32 len, char *out, u32 cap,
                             u32 *pos, int depth)
{
    u32 off = 0;
    int first = 1;
    while (off + 4 <= len) {
        u32 id_len = read_be32(data + off);
        u32 raw_len = id_len & BLOB_ATTR_LEN_MASK;
        u32 pad_len;
        if (raw_len < 4 || off + raw_len > len)
            break;
        if (!first)
            append_char(out, cap, pos, ',');
        first = 0;
        decode_blob_attr(data + off, raw_len, out, cap, pos, depth);
        pad_len = (raw_len + 3) & ~3u;
        if (pad_len == 0 || off + pad_len <= off)
            break;
        off += pad_len;
    }
}

static void decode_message(struct blob_attr *msg, char *out, u32 cap)
{
    u32 id_len;
    u32 payload_len;
    u32 pos = 0;
    out[0] = 0;
    if (!msg) {
        append_str(out, cap, &pos, "<null>");
        return;
    }
    id_len = read_be32((const u8 *)msg);
    if ((id_len & BLOB_ATTR_LEN_MASK) < 4) {
        append_str(out, cap, &pos, "<invalid>");
        return;
    }
    payload_len = (id_len & BLOB_ATTR_LEN_MASK) - 4;
    decode_blob_list((const u8 *)msg + 4, payload_len, out, cap, &pos, 0);
    if (!out[0])
        append_str(out, cap, &pos, "{}");
}

static int find_blob_string_attr(const struct blob_attr *msg, const char *key,
                                 const char **out, u32 *out_len)
{
    const u8 *data;
    u32 id_len;
    u32 payload_len;
    u32 off = 0;
    usize key_len;

    if (!msg || !key)
        return 0;
    key_len = c_strlen(key);
    id_len = read_be32((const u8 *)msg);
    if ((id_len & BLOB_ATTR_LEN_MASK) < 4)
        return 0;
    payload_len = (id_len & BLOB_ATTR_LEN_MASK) - 4;
    data = (const u8 *)msg + 4;
    while (off + 4 <= payload_len) {
        u32 attr_id_len = read_be32(data + off);
        u32 raw_len = attr_id_len & BLOB_ATTR_LEN_MASK;
        u32 type = (attr_id_len & BLOB_ATTR_ID_MASK) >> 24;
        int extended = (attr_id_len & BLOB_ATTR_EXTENDED) != 0;
        u32 pad_len;

        if (raw_len < 4 || off + raw_len > payload_len)
            break;
        if (extended) {
            const u8 *payload = data + off + 4;
            u32 payload_len_attr = raw_len - 4;
            if (payload_len_attr >= 2) {
                u32 name_len = read_be16(payload);
                u32 hdr_len = (2 + name_len + 1 + 3) & ~3u;
                if (hdr_len <= payload_len_attr) {
                    const char *name = (const char *)(payload + 2);
                    const u8 *value = payload + hdr_len;
                    u32 value_len = payload_len_attr - hdr_len;
                    if ((usize)name_len == key_len &&
                        __builtin_memcmp(name, key, name_len) == 0) {
                        u32 len = 0;
                        if (type != BLOBMSG_TYPE_STRING)
                            return 0;
                        while (len < value_len && value[len])
                            len++;
                        *out = (const char *)value;
                        *out_len = len;
                        return 1;
                    }
                }
            }
        }
        pad_len = (raw_len + 3) & ~3u;
        if (pad_len == 0 || off + pad_len <= off)
            break;
        off += pad_len;
    }
    return 0;
}

static int get_ubus_dialog_id(const struct blob_attr *msg,
                              const char **dialog, u32 *dialog_len)
{
    if (!find_blob_string_attr(msg, "dialog_id", dialog, dialog_len))
        return 0;
    return *dialog_len > 0;
}

static void open_log(void)
{
    const char *path;
    if (log_fd >= 0)
        return;
    path = getenv("XIAODU_UBUS_LOG");
    if (!path || !path[0])
        path = "/tmp/xiaoai_ubus_hook.log";
    log_fd = open(path, O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC, 0644);
}

static void open_call_log(void)
{
    if (call_log_fd >= 0)
        return;
    call_log_fd = open(CALL_LOG_PATH,
                       O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC, 0644);
}

static void log_line(const char *line)
{
    struct timeval tv;
    char prefix[96];
    u32 pos = 0;
    u32 count;

    if (!target_process || log_fd < 0 || !real_write)
        return;
    spin_lock(&log_lock);
    count = __atomic_add_fetch(&log_count, 1, __ATOMIC_RELAXED);
    if (count > MAX_LOG_LINES) {
        if (count == MAX_LOG_LINES + 1) {
            const char note[] = "[xiaodu-ubus-hook] log line limit reached\012";
            real_write(log_fd, note, sizeof(note) - 1);
        }
        spin_unlock(&log_lock);
        return;
    }

    gettimeofday(&tv, 0);
    append_char(prefix, sizeof(prefix), &pos, '[');
    append_u32_dec(prefix, sizeof(prefix), &pos, (u32)tv.tv_sec);
    append_char(prefix, sizeof(prefix), &pos, '.');
    if (tv.tv_usec < 100000)
        append_char(prefix, sizeof(prefix), &pos, '0');
    if (tv.tv_usec < 10000)
        append_char(prefix, sizeof(prefix), &pos, '0');
    if (tv.tv_usec < 1000)
        append_char(prefix, sizeof(prefix), &pos, '0');
    if (tv.tv_usec < 100)
        append_char(prefix, sizeof(prefix), &pos, '0');
    if (tv.tv_usec < 10)
        append_char(prefix, sizeof(prefix), &pos, '0');
    append_u32_dec(prefix, sizeof(prefix), &pos, (u32)tv.tv_usec);
    append_str(prefix, sizeof(prefix), &pos, " pid=");
    append_u32_dec(prefix, sizeof(prefix), &pos, (u32)getpid());
    append_str(prefix, sizeof(prefix), &pos, "] ");

    real_write(log_fd, prefix, pos);
    real_write(log_fd, line, c_strlen(line));
    real_write(log_fd, "\n", 1);
    spin_unlock(&log_lock);
}

static void log_ubus_call(const char *method, const struct blob_attr *msg)
{
    struct timeval tv;
    char header[512];
    char *args;
    const u8 *raw = (const u8 *)msg;
    u32 raw_len = 0;
    u32 cap;
    u32 hpos = 0;

    if (!target_process || call_log_fd < 0 || !real_write)
        return;
    if (raw) {
        u32 id_len = read_be32(raw);
        if ((id_len & BLOB_ATTR_LEN_MASK) >= 4)
            raw_len = id_len & BLOB_ATTR_LEN_MASK;
    }
    cap = raw_len * 4u + 2048u;
    args = (char *)malloc(cap);
    if (!args)
        return;
    decode_message((struct blob_attr *)msg, args, cap);

    gettimeofday(&tv, 0);
    append_char(header, sizeof(header), &hpos, '[');
    append_u32_dec(header, sizeof(header), &hpos, (u32)tv.tv_sec);
    append_char(header, sizeof(header), &hpos, '.');
    if (tv.tv_usec < 100000)
        append_char(header, sizeof(header), &hpos, '0');
    if (tv.tv_usec < 10000)
        append_char(header, sizeof(header), &hpos, '0');
    if (tv.tv_usec < 1000)
        append_char(header, sizeof(header), &hpos, '0');
    if (tv.tv_usec < 100)
        append_char(header, sizeof(header), &hpos, '0');
    if (tv.tv_usec < 10)
        append_char(header, sizeof(header), &hpos, '0');
    append_u32_dec(header, sizeof(header), &hpos, (u32)tv.tv_usec);
    append_str(header, sizeof(header), &hpos, "] method=");
    append_escaped(header, sizeof(header), &hpos,
                   method ? method : "<null>",
                   method ? (u32)c_strlen(method) : 6);
    append_str(header, sizeof(header), &hpos, " args=");

    spin_lock(&call_log_lock);
    real_write(call_log_fd, header, hpos);
    real_write(call_log_fd, args, c_strlen(args));
    real_write(call_log_fd, "\n", 1);
    spin_unlock(&call_log_lock);
    free(args);
}

static void log_instruction_action(const char *action,
                                   const char *ns, u32 ns_len,
                                   const char *name, u32 name_len,
                                   const char *dialog, u32 dialog_len,
                                   const char *reason)
{
    char line[MAX_LINE];
    u32 pos = 0;
    u32 log_no = __atomic_add_fetch(&instruction_log_count, 1,
                                    __ATOMIC_RELAXED);

    if (log_no > MAX_INSTRUCTION_LOGS)
        return;
    append_str(line, sizeof(line), &pos, action);
    append_str(line, sizeof(line), &pos, " instruction ns=");
    append_escaped(line, sizeof(line), &pos, ns, ns_len);
    append_str(line, sizeof(line), &pos, " name=");
    append_escaped(line, sizeof(line), &pos, name, name_len);
    append_str(line, sizeof(line), &pos, " dialog=");
    append_escaped(line, sizeof(line), &pos, dialog, dialog_len);
    if (reason) {
        append_str(line, sizeof(line), &pos, " reason=");
        append_str(line, sizeof(line), &pos, reason);
    }
    log_line(line);
}

static void log_tts_write_suppressed(const char *op, int fd,
                                     const char *path, u32 len)
{
    char line[MAX_LINE];
    u32 pos = 0;
    u32 suppress_no = __atomic_add_fetch(&tts_suppress_count, 1,
                                          __ATOMIC_RELAXED);

    if (!log_io && suppress_no > MAX_TTS_SUPPRESS_LOGS)
        return;

    append_str(line, sizeof(line), &pos, "suppress ");
    append_str(line, sizeof(line), &pos, op);
    append_str(line, sizeof(line), &pos, " fd=");
    append_i32_dec(line, sizeof(line), &pos, fd);
    append_str(line, sizeof(line), &pos, " len=");
    append_u32_dec(line, sizeof(line), &pos, len);
    append_str(line, sizeof(line), &pos, " path=");
    append_escaped(line, sizeof(line), &pos, path, (u32)c_strlen(path));
    log_line(line);
}

static void resolve_real_functions(void)
{
    real_ubus_invoke_fd = (ubus_invoke_fd_fn)dlsym(RTLD_NEXT, "ubus_invoke_fd");
    real_ubus_lookup_id = (ubus_lookup_id_fn)dlsym(RTLD_NEXT, "ubus_lookup_id");
    real_system = (system_fn)dlsym(RTLD_NEXT, "system");
    real_popen = (popen_fn)dlsym(RTLD_NEXT, "popen");
    real_sendto = (sendto_fn)dlsym(RTLD_NEXT, "sendto");
    real_write = (write_fn)dlsym(RTLD_NEXT, "write");
    real_fwrite = (fwrite_fn)dlsym(RTLD_NEXT, "fwrite");
    real_fileno = (fileno_fn)dlsym(RTLD_NEXT, "fileno");
    real_instruction_build = (instruction_build_fn)dlsym(
        RTLD_NEXT, INSTRUCTION_BUILD_SYMBOL);
}

static void ensure_initialized(void)
{
    if (__atomic_load_n(&initialized, __ATOMIC_ACQUIRE))
        return;
    spin_lock(&init_lock);
    if (!initialized) {
        target_process = is_target_process();
        if (target_process) {
            resolve_real_functions();
            open_log();
            open_call_log();
            observe_mode = getenv("XIAODU_UBUS_HOOK_OBSERVE") != 0;
            log_sendto = getenv("XIAODU_UBUS_HOOK_SENDTO") != 0 || observe_mode;
            log_io = getenv("XIAODU_UBUS_HOOK_IO") != 0 || observe_mode;
        }
        __atomic_store_n(&initialized, 1, __ATOMIC_RELEASE);
    }
    spin_unlock(&init_lock);
}

__attribute__((constructor)) static void xiaoai_ubus_hook_init(void)
{
    ensure_initialized();
}

static void remember_object(u32 id, const char *path)
{
    int i;
    if (!path || !path[0])
        return;
    spin_lock(&object_lock);
    for (i = 0; i < object_count; i++) {
        if (objects[i].id == id) {
            usize n = c_strlen(path);
            if (n >= sizeof(objects[i].name))
                n = sizeof(objects[i].name) - 1;
            __builtin_memcpy(objects[i].name, path, n);
            objects[i].name[n] = 0;
            spin_unlock(&object_lock);
            return;
        }
    }
    if (object_count < MAX_OBJECTS) {
        usize n = c_strlen(path);
        if (n >= sizeof(objects[object_count].name))
            n = sizeof(objects[object_count].name) - 1;
        objects[object_count].id = id;
        __builtin_memcpy(objects[object_count].name, path, n);
        objects[object_count].name[n] = 0;
        object_count++;
    }
    spin_unlock(&object_lock);
}

static void get_object_name(u32 id, char *out, u32 cap)
{
    int i;
    out[0] = 0;
    spin_lock(&object_lock);
    for (i = 0; i < object_count; i++) {
        if (objects[i].id == id) {
            u32 pos = 0;
            append_str(out, cap, &pos, objects[i].name);
            break;
        }
    }
    spin_unlock(&object_lock);
    if (!out[0]) {
        u32 pos = 0;
        append_str(out, cap, &pos, "obj");
    }
}

int xiaodu_instruction_build_hook(const void *json_obj, void *out)
    __asm__(INSTRUCTION_BUILD_SYMBOL);

int xiaodu_instruction_build_hook(const void *json_obj, void *out)
{
    const char *data = 0;
    u32 data_len = 0;

    ensure_initialized();
    if (!real_instruction_build)
        real_instruction_build = (instruction_build_fn)dlsym(
            RTLD_NEXT, INSTRUCTION_BUILD_SYMBOL);
    if (!target_process || !real_instruction_build)
        return real_instruction_build
                   ? real_instruction_build(json_obj, out) : 0;

    if (json_obj) {
        const u8 *obj = (const u8 *)json_obj;
        __builtin_memcpy(&data, obj, sizeof(data));
        __builtin_memcpy(&data_len, obj + sizeof(data),
                         sizeof(data_len));
        if (data && data_len > 0) {
            char ns[64];
            char name[64];
            char dialog[MAX_DIALOG_ID];
            u32 ns_len = 0;
            u32 name_len = 0;
            u32 dialog_len = 0;
            u32 scan_len = data_len > MAX_INSTRUCTION_SCAN
                               ? MAX_INSTRUCTION_SCAN : data_len;

            ns[0] = 0;
            name[0] = 0;
            dialog[0] = 0;
            if (parse_instruction_header(data, scan_len,
                                         ns, sizeof(ns), &ns_len,
                                         name, sizeof(name), &name_len,
                                         dialog, sizeof(dialog),
                                         &dialog_len)) {
                if (str_eq_lit(ns, ns_len, "SpeechRecognizer")) {
                    if (dialog_len > 0)
                        remember_user_dialog(dialog, dialog_len);
                } else if (str_eq_lit(ns, ns_len,
                                      "SpeechSynthesizer")) {
                    int internal_tts = !is_user_dialog(dialog, dialog_len);
                    int allowed_dialog = is_allowed_dialog(dialog,
                                                           dialog_len);

                    if (!observe_mode && !internal_tts &&
                        !allowed_dialog) {
                        log_instruction_action("suppress", ns, ns_len,
                                               name, name_len,
                                               dialog, dialog_len, 0);
                        return 0;
                    }
                    if (observe_mode) {
                        log_instruction_action(
                            "observe", ns, ns_len, name, name_len,
                            dialog, dialog_len,
                            internal_tts ? "internal"
                                         : (allowed_dialog
                                                ? "allow_dialog"
                                                : "user_dialog"));
                    } else {
                        log_instruction_action(
                            "allow", ns, ns_len, name, name_len,
                            dialog, dialog_len,
                            internal_tts ? "internal" : "allow_dialog");
                    }
                }
            }
        }
    }
    return real_instruction_build(json_obj, out);
}

int ubus_lookup_id(void *ctx, const char *path, u32 *id)
{
    int rc;
    ensure_initialized();
    if (!real_ubus_lookup_id)
        return -1;
    rc = real_ubus_lookup_id(ctx, path, id);
    if (target_process && rc == 0 && id) {
        char line[256];
        u32 pos = 0;
        remember_object(*id, path);
        append_str(line, sizeof(line), &pos, "lookup path=");
        append_escaped(line, sizeof(line), &pos, path ? path : "<null>",
                       path ? (u32)c_strlen(path) : 6);
        append_str(line, sizeof(line), &pos, " obj=0x");
        append_hex_u32(line, sizeof(line), &pos, *id);
        log_line(line);
    }
    return rc;
}

int ubus_invoke_fd(void *ctx, u32 obj, const char *method,
                   struct blob_attr *msg, void *cb, void *priv,
                   int timeout, int fd)
{
    char object_name[64];
    char fields[MAX_FIELDS];
    char line[MAX_LINE];
    const char *dialog = 0;
    const char *reason;
    u32 dialog_len = 0;
    u32 pos = 0;
    int has_dialog;
    int user_dialog;
    int allowed_dialog;
    int suppressed;

    ensure_initialized();
    if (!target_process)
        return real_ubus_invoke_fd ? real_ubus_invoke_fd(
            ctx, obj, method, msg, cb, priv, timeout, fd) : -1;

    get_object_name(obj, object_name, sizeof(object_name));
    has_dialog = get_ubus_dialog_id(msg, &dialog, &dialog_len);
    suppressed = should_suppress(object_name, method);
    user_dialog = 0;
    allowed_dialog = 0;
    if (suppressed) {
        user_dialog = has_dialog && is_user_dialog(dialog, dialog_len);
        if (!user_dialog) {
            suppressed = 0;
            reason = has_dialog ? "internal" : "missing_dialog";
        } else {
            allowed_dialog = is_allowed_dialog(dialog, dialog_len);
            if (allowed_dialog) {
                suppressed = 0;
                reason = "allow_dialog";
            } else {
                reason = "user_dialog";
            }
        }
    } else {
        reason = observe_mode ? "observe" : "other";
    }
    decode_message(msg, fields, sizeof(fields));
    append_str(line, sizeof(line), &pos,
               suppressed ? "suppress obj=" : "invoke obj=");
    append_str(line, sizeof(line), &pos, object_name);
    append_str(line, sizeof(line), &pos, "(0x");
    append_hex_u32(line, sizeof(line), &pos, obj);
    append_str(line, sizeof(line), &pos, ") method=");
    append_escaped(line, sizeof(line), &pos, method ? method : "<null>",
                   method ? (u32)c_strlen(method) : 6);
    append_str(line, sizeof(line), &pos, " dialog=");
    if (has_dialog)
        append_escaped(line, sizeof(line), &pos, dialog, dialog_len);
    else
        append_str(line, sizeof(line), &pos, "<none>");
    append_str(line, sizeof(line), &pos, " reason=");
    append_str(line, sizeof(line), &pos, reason);
    append_str(line, sizeof(line), &pos, " timeout=");
    append_i32_dec(line, sizeof(line), &pos, timeout);
    append_str(line, sizeof(line), &pos, " fd=");
    append_i32_dec(line, sizeof(line), &pos, fd);
    append_str(line, sizeof(line), &pos, " msg=");
    append_str(line, sizeof(line), &pos, fields);
    log_line(line);
    log_ubus_call(method, msg);

    if (suppressed)
        return 0;

    if (!real_ubus_invoke_fd)
        return -1;
    return real_ubus_invoke_fd(ctx, obj, method, msg, cb, priv, timeout, fd);
}

int system(const char *command)
{
    ensure_initialized();
    if (target_process) {
        char line[MAX_LINE];
        u32 pos = 0;
        append_str(line, sizeof(line), &pos, "system cmd=");
        append_escaped(line, sizeof(line), &pos,
                       command ? command : "<null>",
                       command ? (u32)c_strlen(command) : 6);
        log_line(line);
    }
    if (!real_system)
        return -1;
    return real_system(command);
}

void *popen(const char *command, const char *type)
{
    ensure_initialized();
    if (target_process) {
        char line[MAX_LINE];
        u32 pos = 0;
        append_str(line, sizeof(line), &pos, "popen type=");
        append_escaped(line, sizeof(line), &pos, type ? type : "<null>",
                       type ? (u32)c_strlen(type) : 6);
        append_str(line, sizeof(line), &pos, " cmd=");
        append_escaped(line, sizeof(line), &pos,
                       command ? command : "<null>",
                       command ? (u32)c_strlen(command) : 6);
        log_line(line);
    }
    if (!real_popen)
        return 0;
    return real_popen(command, type);
}

ssize sendto(int fd, const void *buf, usize len, int flags,
             const void *addr, unsigned int addrlen)
{
    ensure_initialized();
    if (target_process && log_sendto && len > 0) {
        u32 count = __atomic_add_fetch(&sendto_count, 1, __ATOMIC_RELAXED);
        if (count <= MAX_SENDTO_LINES) {
            char line[MAX_LINE];
            char path[256];
            u32 pos = 0;
            u32 n = len > 32 ? 32 : (u32)len;
            format_fd_path(fd, path, sizeof(path));
            append_str(line, sizeof(line), &pos, "sendto fd=");
            append_i32_dec(line, sizeof(line), &pos, fd);
            append_str(line, sizeof(line), &pos, " len=");
            append_u32_dec(line, sizeof(line), &pos, (u32)len);
            append_str(line, sizeof(line), &pos, " flags=");
            append_i32_dec(line, sizeof(line), &pos, flags);
            append_str(line, sizeof(line), &pos, " path=");
            append_escaped(line, sizeof(line), &pos, path, (u32)c_strlen(path));
            append_str(line, sizeof(line), &pos, " target=");
            append_sockaddr(line, sizeof(line), &pos, addr, addrlen);
            append_str(line, sizeof(line), &pos, " hex=");
            append_hex_preview(line, sizeof(line), &pos, buf, n);
            log_line(line);
        } else if (count == MAX_SENDTO_LINES + 1) {
            log_line("sendto log line limit reached");
        }
    }
    if (!real_sendto)
        return -1;
    return real_sendto(fd, buf, len, flags, addr, addrlen);
}

ssize write(int fd, const void *buf, usize count)
{
    if (!real_write) {
        if (__atomic_test_and_set(&resolving_write, __ATOMIC_ACQUIRE))
            return (ssize)syscall(4, fd, buf, count);
        real_write = (write_fn)dlsym(RTLD_NEXT, "write");
        __atomic_clear(&resolving_write, __ATOMIC_RELEASE);
        if (!real_write)
            return (ssize)syscall(4, fd, buf, count);
    }
    ensure_initialized();
    if (target_process && count > 0 && fd > 2 && fd != log_fd) {
        char path[256];
        format_fd_path(fd, path, sizeof(path));
        if (!observe_mode && is_tts_write_path(path) &&
            !is_seekable_fd(fd) && !is_agent_tts_path(path) &&
            !is_allowed_tts_dialog_path(path)) {
            log_tts_write_suppressed("write", fd, path, (u32)count);
            return (ssize)count;
        }
        if (log_io && !is_inet_socket(fd) &&
            (count >= 32 || starts_with(path, "/tmp/"))) {
            u32 log_no = __atomic_add_fetch(&io_count, 1, __ATOMIC_RELAXED);
            if (log_no <= MAX_IO_LINES) {
                char line[MAX_LINE];
                u32 pos = 0;
                u32 n = count > 32 ? 32 : (u32)count;
                append_str(line, sizeof(line), &pos, "write fd=");
                append_i32_dec(line, sizeof(line), &pos, fd);
                append_str(line, sizeof(line), &pos, " len=");
                append_u32_dec(line, sizeof(line), &pos, (u32)count);
                append_str(line, sizeof(line), &pos, " path=");
                append_escaped(line, sizeof(line), &pos, path,
                               (u32)c_strlen(path));
                append_str(line, sizeof(line), &pos, " hex=");
                append_hex_preview(line, sizeof(line), &pos, buf, n);
                log_line(line);
            } else if (log_no == MAX_IO_LINES + 1) {
                log_line("io log line limit reached");
            }
        }
    }
    return real_write(fd, buf, count);
}

u32 fwrite(const void *ptr, u32 size, u32 nmemb, void *stream)
{
    if (!real_fwrite)
        real_fwrite = (fwrite_fn)dlsym(RTLD_NEXT, "fwrite");
    if (!real_fwrite)
        return 0;
    ensure_initialized();
    if (target_process && ptr && size > 0 && nmemb > 0) {
        int fd = real_fileno ? real_fileno(stream) : -1;
        if (fd > 2 && fd != log_fd) {
            char path[256];
            u32 total = size * nmemb;
            format_fd_path(fd, path, sizeof(path));
            if (!observe_mode && is_tts_write_path(path) &&
                !is_seekable_fd(fd) && !is_agent_tts_path(path) &&
                !is_allowed_tts_dialog_path(path)) {
                log_tts_write_suppressed("fwrite", fd, path, total);
                return nmemb;
            }
            if (log_io && !is_inet_socket(fd) &&
                (total >= 32 || starts_with(path, "/tmp/"))) {
                u32 log_no = __atomic_add_fetch(&io_count, 1, __ATOMIC_RELAXED);
                if (log_no <= MAX_IO_LINES) {
                    char line[MAX_LINE];
                    u32 pos = 0;
                    u32 n = total > 32 ? 32 : (u32)total;
                    append_str(line, sizeof(line), &pos, "fwrite fd=");
                    append_i32_dec(line, sizeof(line), &pos, fd);
                    append_str(line, sizeof(line), &pos, " size=");
                    append_u32_dec(line, sizeof(line), &pos, (u32)size);
                    append_str(line, sizeof(line), &pos, " nmemb=");
                    append_u32_dec(line, sizeof(line), &pos, (u32)nmemb);
                    append_str(line, sizeof(line), &pos, " total=");
                    append_u32_dec(line, sizeof(line), &pos, (u32)total);
                    append_str(line, sizeof(line), &pos, " path=");
                    append_escaped(line, sizeof(line), &pos, path,
                                   (u32)c_strlen(path));
                    append_str(line, sizeof(line), &pos, " hex=");
                    append_hex_preview(line, sizeof(line), &pos, ptr, n);
                    log_line(line);
                } else if (log_no == MAX_IO_LINES + 1) {
                    log_line("io log line limit reached");
                }
            }
        }
    }
    return real_fwrite(ptr, size, nmemb, stream);
}
