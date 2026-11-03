/*
 * Syscall-boundary recorder for the read-only-source test.
 *
 * Loaded with LD_PRELOAD into the lifecycle process, it wraps the libc entry
 * points every file mutation in this codebase goes through and appends one
 * line per call to the file named by KH_PROBE_LOG:
 *
 *   EV<TAB><op><TAB><mutating 0|1><TAB><resolved path>
 *
 * Calls are recorded before the real call runs, so an attempt that fails still
 * shows up: the read-only-source guarantee is "no write is attempted", not "no
 * write succeeded". Paths arrive either absolute or relative to a directory
 * handle (the sync engine anchors writes on dirfds), so the recorder resolves
 * the base through /proc/self/fd. A path it cannot resolve is written with a
 * leading '?', which the test treats as a failure rather than silently
 * ignoring.
 *
 * Not intercepted: the openat2 read-only raw syscall in sync/safe_root.rs and
 * fd-only calls (fchmod, ftruncate). Every mutating path in the backend opens
 * or creates through the symbols below.
 */

#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <stdarg.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/types.h>
#include <time.h>
#include <unistd.h>

#define KH_PROBE_PATH_MAX 4096

static int kh_probe_fd = -1;

__attribute__((constructor)) static void kh_probe_init(void) {
    const char *log = getenv("KH_PROBE_LOG");
    if (log == NULL || *log == '\0') {
        return;
    }
    int (*real_open)(const char *, int, ...) = (int (*)(const char *, int, ...))dlsym(RTLD_NEXT, "open64");
    if (real_open == NULL) {
        real_open = (int (*)(const char *, int, ...))dlsym(RTLD_NEXT, "open");
    }
    if (real_open == NULL) {
        return;
    }
    kh_probe_fd = real_open(log, O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC, 0644);
}

static void kh_record(const char *op, int mutating, const char *path) {
    if (kh_probe_fd < 0) {
        return;
    }
    char line[KH_PROBE_PATH_MAX + 64];
    int n = snprintf(line, sizeof(line), "EV\t%s\t%d\t%s\n", op, mutating,
                     path == NULL ? "?" : path);
    if (n > 0) {
        ssize_t ignored = write(kh_probe_fd, line, (size_t)n);
        (void)ignored;
    }
}

static void kh_resolve(int dirfd, const char *path, char *out, size_t out_len) {
    if (path == NULL) {
        snprintf(out, out_len, "?");
        return;
    }
    if (path[0] == '/') {
        snprintf(out, out_len, "%s", path);
        return;
    }
    char base[KH_PROBE_PATH_MAX];
    if (dirfd == AT_FDCWD) {
        if (getcwd(base, sizeof(base)) == NULL) {
            snprintf(out, out_len, "?%s", path);
            return;
        }
    } else {
        char link[64];
        snprintf(link, sizeof(link), "/proc/self/fd/%d", dirfd);
        ssize_t n = readlink(link, base, sizeof(base) - 1);
        if (n <= 0) {
            snprintf(out, out_len, "?%s", path);
            return;
        }
        base[n] = '\0';
    }
    snprintf(out, out_len, "%s/%s", base, path);
}

/* A read-only open is not a mutation; any write intent is. */
static int kh_open_mutates(int flags) {
    return (flags & (O_WRONLY | O_RDWR | O_CREAT | O_TRUNC | O_APPEND)) != 0;
}

int open(const char *path, int flags, ...) {
    static int (*real)(const char *, int, ...) = NULL;
    if (real == NULL) {
        real = (int (*)(const char *, int, ...))dlsym(RTLD_NEXT, "open");
    }
    mode_t mode = 0;
    if (flags & (O_CREAT | O_TMPFILE)) {
        va_list ap;
        va_start(ap, flags);
        mode = (mode_t)va_arg(ap, int);
        va_end(ap);
    }
    char resolved[KH_PROBE_PATH_MAX];
    kh_resolve(AT_FDCWD, path, resolved, sizeof(resolved));
    kh_record("open", kh_open_mutates(flags), resolved);
    return real(path, flags, mode);
}

int open64(const char *path, int flags, ...) {
    static int (*real)(const char *, int, ...) = NULL;
    if (real == NULL) {
        real = (int (*)(const char *, int, ...))dlsym(RTLD_NEXT, "open64");
    }
    mode_t mode = 0;
    if (flags & (O_CREAT | O_TMPFILE)) {
        va_list ap;
        va_start(ap, flags);
        mode = (mode_t)va_arg(ap, int);
        va_end(ap);
    }
    char resolved[KH_PROBE_PATH_MAX];
    kh_resolve(AT_FDCWD, path, resolved, sizeof(resolved));
    kh_record("open64", kh_open_mutates(flags), resolved);
    return real(path, flags, mode);
}

int openat(int dirfd, const char *path, int flags, ...) {
    static int (*real)(int, const char *, int, ...) = NULL;
    if (real == NULL) {
        real = (int (*)(int, const char *, int, ...))dlsym(RTLD_NEXT, "openat");
    }
    mode_t mode = 0;
    if (flags & (O_CREAT | O_TMPFILE)) {
        va_list ap;
        va_start(ap, flags);
        mode = (mode_t)va_arg(ap, int);
        va_end(ap);
    }
    char resolved[KH_PROBE_PATH_MAX];
    kh_resolve(dirfd, path, resolved, sizeof(resolved));
    kh_record("openat", kh_open_mutates(flags), resolved);
    return real(dirfd, path, flags, mode);
}

int openat64(int dirfd, const char *path, int flags, ...) {
    static int (*real)(int, const char *, int, ...) = NULL;
    if (real == NULL) {
        real = (int (*)(int, const char *, int, ...))dlsym(RTLD_NEXT, "openat64");
    }
    mode_t mode = 0;
    if (flags & (O_CREAT | O_TMPFILE)) {
        va_list ap;
        va_start(ap, flags);
        mode = (mode_t)va_arg(ap, int);
        va_end(ap);
    }
    char resolved[KH_PROBE_PATH_MAX];
    kh_resolve(dirfd, path, resolved, sizeof(resolved));
    kh_record("openat64", kh_open_mutates(flags), resolved);
    return real(dirfd, path, flags, mode);
}

int creat(const char *path, mode_t mode) {
    static int (*real)(const char *, mode_t) = NULL;
    if (real == NULL) {
        real = (int (*)(const char *, mode_t))dlsym(RTLD_NEXT, "creat");
    }
    char resolved[KH_PROBE_PATH_MAX];
    kh_resolve(AT_FDCWD, path, resolved, sizeof(resolved));
    kh_record("creat", 1, resolved);
    return real(path, mode);
}

int creat64(const char *path, mode_t mode) {
    static int (*real)(const char *, mode_t) = NULL;
    if (real == NULL) {
        real = (int (*)(const char *, mode_t))dlsym(RTLD_NEXT, "creat64");
    }
    char resolved[KH_PROBE_PATH_MAX];
    kh_resolve(AT_FDCWD, path, resolved, sizeof(resolved));
    kh_record("creat64", 1, resolved);
    return real(path, mode);
}

int mkdir(const char *path, mode_t mode) {
    static int (*real)(const char *, mode_t) = NULL;
    if (real == NULL) {
        real = (int (*)(const char *, mode_t))dlsym(RTLD_NEXT, "mkdir");
    }
    char resolved[KH_PROBE_PATH_MAX];
    kh_resolve(AT_FDCWD, path, resolved, sizeof(resolved));
    kh_record("mkdir", 1, resolved);
    return real(path, mode);
}

int mkdirat(int dirfd, const char *path, mode_t mode) {
    static int (*real)(int, const char *, mode_t) = NULL;
    if (real == NULL) {
        real = (int (*)(int, const char *, mode_t))dlsym(RTLD_NEXT, "mkdirat");
    }
    char resolved[KH_PROBE_PATH_MAX];
    kh_resolve(dirfd, path, resolved, sizeof(resolved));
    kh_record("mkdirat", 1, resolved);
    return real(dirfd, path, mode);
}

int rename(const char *from, const char *to) {
    static int (*real)(const char *, const char *) = NULL;
    if (real == NULL) {
        real = (int (*)(const char *, const char *))dlsym(RTLD_NEXT, "rename");
    }
    char resolved[KH_PROBE_PATH_MAX];
    kh_resolve(AT_FDCWD, to, resolved, sizeof(resolved));
    kh_record("rename", 1, resolved);
    return real(from, to);
}

int renameat(int from_dirfd, const char *from, int to_dirfd, const char *to) {
    static int (*real)(int, const char *, int, const char *) = NULL;
    if (real == NULL) {
        real = (int (*)(int, const char *, int, const char *))dlsym(RTLD_NEXT, "renameat");
    }
    char resolved[KH_PROBE_PATH_MAX];
    kh_resolve(to_dirfd, to, resolved, sizeof(resolved));
    kh_record("renameat", 1, resolved);
    return real(from_dirfd, from, to_dirfd, to);
}

int renameat2(int from_dirfd, const char *from, int to_dirfd, const char *to, unsigned int flags) {
    static int (*real)(int, const char *, int, const char *, unsigned int) = NULL;
    if (real == NULL) {
        real = (int (*)(int, const char *, int, const char *, unsigned int))dlsym(RTLD_NEXT, "renameat2");
    }
    char resolved[KH_PROBE_PATH_MAX];
    kh_resolve(to_dirfd, to, resolved, sizeof(resolved));
    kh_record("renameat2", 1, resolved);
    return real(from_dirfd, from, to_dirfd, to, flags);
}

int unlink(const char *path) {
    static int (*real)(const char *) = NULL;
    if (real == NULL) {
        real = (int (*)(const char *))dlsym(RTLD_NEXT, "unlink");
    }
    char resolved[KH_PROBE_PATH_MAX];
    kh_resolve(AT_FDCWD, path, resolved, sizeof(resolved));
    kh_record("unlink", 1, resolved);
    return real(path);
}

int unlinkat(int dirfd, const char *path, int flags) {
    static int (*real)(int, const char *, int) = NULL;
    if (real == NULL) {
        real = (int (*)(int, const char *, int))dlsym(RTLD_NEXT, "unlinkat");
    }
    char resolved[KH_PROBE_PATH_MAX];
    kh_resolve(dirfd, path, resolved, sizeof(resolved));
    kh_record("unlinkat", 1, resolved);
    return real(dirfd, path, flags);
}

int rmdir(const char *path) {
    static int (*real)(const char *) = NULL;
    if (real == NULL) {
        real = (int (*)(const char *))dlsym(RTLD_NEXT, "rmdir");
    }
    char resolved[KH_PROBE_PATH_MAX];
    kh_resolve(AT_FDCWD, path, resolved, sizeof(resolved));
    kh_record("rmdir", 1, resolved);
    return real(path);
}

int chmod(const char *path, mode_t mode) {
    static int (*real)(const char *, mode_t) = NULL;
    if (real == NULL) {
        real = (int (*)(const char *, mode_t))dlsym(RTLD_NEXT, "chmod");
    }
    char resolved[KH_PROBE_PATH_MAX];
    kh_resolve(AT_FDCWD, path, resolved, sizeof(resolved));
    kh_record("chmod", 1, resolved);
    return real(path, mode);
}

int fchmodat(int dirfd, const char *path, mode_t mode, int flags) {
    static int (*real)(int, const char *, mode_t, int) = NULL;
    if (real == NULL) {
        real = (int (*)(int, const char *, mode_t, int))dlsym(RTLD_NEXT, "fchmodat");
    }
    char resolved[KH_PROBE_PATH_MAX];
    kh_resolve(dirfd, path, resolved, sizeof(resolved));
    kh_record("fchmodat", 1, resolved);
    return real(dirfd, path, mode, flags);
}

int truncate(const char *path, off_t length) {
    static int (*real)(const char *, off_t) = NULL;
    if (real == NULL) {
        real = (int (*)(const char *, off_t))dlsym(RTLD_NEXT, "truncate");
    }
    char resolved[KH_PROBE_PATH_MAX];
    kh_resolve(AT_FDCWD, path, resolved, sizeof(resolved));
    kh_record("truncate", 1, resolved);
    return real(path, length);
}

int symlink(const char *target, const char *path) {
    static int (*real)(const char *, const char *) = NULL;
    if (real == NULL) {
        real = (int (*)(const char *, const char *))dlsym(RTLD_NEXT, "symlink");
    }
    char resolved[KH_PROBE_PATH_MAX];
    kh_resolve(AT_FDCWD, path, resolved, sizeof(resolved));
    kh_record("symlink", 1, resolved);
    return real(target, path);
}

int symlinkat(const char *target, int dirfd, const char *path) {
    static int (*real)(const char *, int, const char *) = NULL;
    if (real == NULL) {
        real = (int (*)(const char *, int, const char *))dlsym(RTLD_NEXT, "symlinkat");
    }
    char resolved[KH_PROBE_PATH_MAX];
    kh_resolve(dirfd, path, resolved, sizeof(resolved));
    kh_record("symlinkat", 1, resolved);
    return real(target, dirfd, path);
}

int link(const char *from, const char *to) {
    static int (*real)(const char *, const char *) = NULL;
    if (real == NULL) {
        real = (int (*)(const char *, const char *))dlsym(RTLD_NEXT, "link");
    }
    char resolved[KH_PROBE_PATH_MAX];
    kh_resolve(AT_FDCWD, to, resolved, sizeof(resolved));
    kh_record("link", 1, resolved);
    return real(from, to);
}

int linkat(int from_dirfd, const char *from, int to_dirfd, const char *to, int flags) {
    static int (*real)(int, const char *, int, const char *, int) = NULL;
    if (real == NULL) {
        real = (int (*)(int, const char *, int, const char *, int))dlsym(RTLD_NEXT, "linkat");
    }
    char resolved[KH_PROBE_PATH_MAX];
    kh_resolve(to_dirfd, to, resolved, sizeof(resolved));
    kh_record("linkat", 1, resolved);
    return real(from_dirfd, from, to_dirfd, to, flags);
}

int utimensat(int dirfd, const char *path, const struct timespec times[2], int flags) {
    static int (*real)(int, const char *, const struct timespec[2], int) = NULL;
    if (real == NULL) {
        real = (int (*)(int, const char *, const struct timespec[2], int))dlsym(RTLD_NEXT, "utimensat");
    }
    char resolved[KH_PROBE_PATH_MAX];
    kh_resolve(dirfd, path, resolved, sizeof(resolved));
    kh_record("utimensat", 1, resolved);
    return real(dirfd, path, times, flags);
}

int setxattr(const char *path, const char *name, const void *value, size_t size, int flags) {
    static int (*real)(const char *, const char *, const void *, size_t, int) = NULL;
    if (real == NULL) {
        real = (int (*)(const char *, const char *, const void *, size_t, int))dlsym(RTLD_NEXT, "setxattr");
    }
    char resolved[KH_PROBE_PATH_MAX];
    kh_resolve(AT_FDCWD, path, resolved, sizeof(resolved));
    kh_record("setxattr", 1, resolved);
    return real(path, name, value, size, flags);
}

int lsetxattr(const char *path, const char *name, const void *value, size_t size, int flags) {
    static int (*real)(const char *, const char *, const void *, size_t, int) = NULL;
    if (real == NULL) {
        real = (int (*)(const char *, const char *, const void *, size_t, int))dlsym(RTLD_NEXT, "lsetxattr");
    }
    char resolved[KH_PROBE_PATH_MAX];
    kh_resolve(AT_FDCWD, path, resolved, sizeof(resolved));
    kh_record("lsetxattr", 1, resolved);
    return real(path, name, value, size, flags);
}
