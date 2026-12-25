#define _GNU_SOURCE
#include <dlfcn.h>
#include <fcntl.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/sysmacros.h>
#include <unistd.h>

#define FD_CACHE_SIZE 4096
#define CACHE_UNKNOWN 0
#define CACHE_NOT_DS  1
#define CACHE_IS_DS   2

typedef ssize_t (*write_fn_t)(int fd, const void *buf, size_t count);
typedef int (*close_fn_t)(int fd);

static write_fn_t real_write = NULL;
static close_fn_t real_close = NULL;
static int8_t fd_cache[FD_CACHE_SIZE];

static void init_syms(void) {
    if (!__atomic_load_n(&real_write, __ATOMIC_ACQUIRE)) {
        write_fn_t w = (write_fn_t)dlsym(RTLD_NEXT, "write");
        __atomic_store_n(&real_write, w, __ATOMIC_RELEASE);
    }
    if (!__atomic_load_n(&real_close, __ATOMIC_ACQUIRE)) {
        close_fn_t c = (close_fn_t)dlsym(RTLD_NEXT, "close");
        __atomic_store_n(&real_close, c, __ATOMIC_RELEASE);
    }
}

static bool check_dualsense_hidraw(int fd) {
    struct stat st;
    if (fstat(fd, &st) != 0 || !S_ISCHR(st.st_mode)) {
        return false;
    }

    char path[128];
    snprintf(path, sizeof(path), "/sys/dev/char/%u:%u/device/uevent",
             major(st.st_rdev), minor(st.st_rdev));

    int ufd = open(path, O_RDONLY | O_CLOEXEC);
    if (ufd < 0) {
        return false;
    }

    char buf[512];
    ssize_t n = read(ufd, buf, sizeof(buf) - 1);
    if (real_close) {
        real_close(ufd);
    } else {
        close(ufd);
    }
    if (n <= 0) {
        return false;
    }
    buf[n] = '\0';

    /* Match Sony DualSense (054C:0CE6) or DualSense Edge (054C:0DF2) */
    bool has_sony = (strstr(buf, "054C") != NULL || strstr(buf, "054c") != NULL);
    bool has_ds = (strstr(buf, "0CE6") != NULL || strstr(buf, "0ce6") != NULL ||
                   strstr(buf, "0DF2") != NULL || strstr(buf, "0df2") != NULL);
    return has_sony && has_ds;
}

static bool is_dualsense_fd(int fd) {
    if (fd >= 0 && fd < FD_CACHE_SIZE) {
        int8_t cached = __atomic_load_n(&fd_cache[fd], __ATOMIC_RELAXED);
        if (cached != CACHE_UNKNOWN) {
            return cached == CACHE_IS_DS;
        }
        bool ds = check_dualsense_hidraw(fd);
        __atomic_store_n(&fd_cache[fd], ds ? CACHE_IS_DS : CACHE_NOT_DS, __ATOMIC_RELAXED);
        return ds;
    }
    return check_dualsense_hidraw(fd);
}

ssize_t write(int fd, const void *buf, size_t count) {
    init_syms();

    /* Fast path: ignore small writes or null buffers */
    if (!buf || count < 48) {
        return real_write(fd, buf, count);
    }

    const uint8_t *b = (const uint8_t *)buf;
    uint8_t report_id = b[0];

    /* Only inspect DualSense USB Output Report 0x02 (>= 48B) or BT 0x31 (>= 78B) */
    bool is_usb_02 = (report_id == 0x02 && count >= 48);
    bool is_bt_31  = (report_id == 0x31 && count >= 78);
    if (!is_usb_02 && !is_bt_31) {
        return real_write(fd, buf, count);
    }

    if (!is_dualsense_fd(fd)) {
        return real_write(fd, buf, count);
    }

    if (is_usb_02 && count <= 64) {
        uint8_t local[64];
        memcpy(local, b, count);
        /* Strip legacy rumble (0x01, 0x02) and trigger override flags (0x04, 0x08) */
        local[1] &= (uint8_t)~0x0F;
        local[3] = 0; /* motor_right */
        local[4] = 0; /* motor_left */
        return real_write(fd, local, count);
    }

    return real_write(fd, buf, count);
}

int close(int fd) {
    init_syms();
    if (fd >= 0 && fd < FD_CACHE_SIZE) {
        __atomic_store_n(&fd_cache[fd], CACHE_UNKNOWN, __ATOMIC_RELAXED);
    }
    return real_close(fd);
}
