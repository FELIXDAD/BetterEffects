// File-layer accounting for the two local CIFS mounts in this test process.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/uio.h>
#include <time.h>
#include <unistd.h>

static int trace = -1;
static const char *root;
static size_t base;
static ssize_t (*real_read)(int, void *, size_t);
static ssize_t (*real_pread)(int, void *, size_t, off_t);
static ssize_t (*real_readv)(int, const struct iovec *, int);
static ssize_t (*real_preadv)(int, const struct iovec *, int, off_t);

__attribute__((constructor)) static void start(void) {
    real_read = dlsym(RTLD_NEXT, "read");
    real_pread = dlsym(RTLD_NEXT, "pread");
    real_readv = dlsym(RTLD_NEXT, "readv");
    real_preadv = dlsym(RTLD_NEXT, "preadv");
    char exe[2048];
    ssize_t n = readlink("/proc/self/exe",exe,sizeof(exe)-1);
    if(n < 0) return;
    exe[n]=0;
    if (!strstr(exe, "/bae_shell-")) return;
    root = getenv("SMB_MOUNTS");
    const char *out = getenv("TRACE_FILE");
    if (!root || !out) return;
    base = strlen(root);
    trace = open(out,O_WRONLY|O_APPEND|O_CLOEXEC|O_CREAT|O_EXCL,0600);
    if (trace < 0) abort();
}

struct event {
    uint64_t ns, offset, size, bytes;
    uint32_t actor, name;
};

static void account(int fd, const struct iovec *iov, int count, ssize_t n, off_t off) {
    if (n <= 0 || trace < 0) return;
    int saved = errno;
    char link[64], name[4096];
    snprintf(link,sizeof(link),"/proc/self/fd/%d",fd);
    ssize_t len = readlink(link,name,sizeof(name)-1);
    if (len > (ssize_t)base+3 && !memcmp(name,root,base) && name[base]=='/' &&
        (name[base+1]=='0' || name[base+1]=='1') && name[base+2]=='/') {
        name[len]=0;
        struct timespec t;
        clock_gettime(CLOCK_MONOTONIC,&t);
        if (off < 0) off = lseek(fd,0,SEEK_CUR)-n;
        if (off < 0) abort();
        char *path = name + base + 3;
        int log = strstr(path,"/updates/") && strstr(path,".log");
        // Preserve only the generated logs for an exact local range comparison.
        // These private temporary bytes are never uploaded.
        for(int i=0; i<count && n>0; i++) {
            size_t take = iov[i].iov_len < (size_t)n ? iov[i].iov_len : (size_t)n;
            if (!take) continue;
            struct event h = {t.tv_sec*1000000000ULL+t.tv_nsec, off, take, log?take:0,
                              name[base+1]-'0', strlen(path)};
            struct iovec out[]={{&h,sizeof(h)},{path,h.name},{iov[i].iov_base,h.bytes}};
            ssize_t wrote = writev(trace,out,3);
            if (wrote != (ssize_t)(sizeof(h)+h.name+h.bytes)) abort();
            n-=take;
            off+=take;
        }
    }
    errno=saved;
}

ssize_t read(int fd,void *buf,size_t len) {
    if(!real_read) real_read=dlsym(RTLD_NEXT,"read");
    ssize_t n=real_read(fd,buf,len);
    struct iovec iov={buf,len};
    account(fd,&iov,1,n,-1);
    return n;
}
ssize_t pread(int fd,void *buf,size_t len,off_t off) {
    if(!real_pread) real_pread=dlsym(RTLD_NEXT,"pread");
    ssize_t n=real_pread(fd,buf,len,off);
    struct iovec iov={buf,len};
    account(fd,&iov,1,n,off);
    return n;
}
ssize_t pread64(int fd,void *buf,size_t len,off64_t off) {
    return pread(fd,buf,len,off);
}
ssize_t readv(int fd,const struct iovec *iov,int count) {
    if(!real_readv) real_readv=dlsym(RTLD_NEXT,"readv");
    ssize_t n=real_readv(fd,iov,count);
    account(fd,iov,count,n,-1);
    return n;
}
ssize_t preadv(int fd,const struct iovec *iov,int count,off_t off) {
    if(!real_preadv) real_preadv=dlsym(RTLD_NEXT,"preadv");
    ssize_t n=real_preadv(fd,iov,count,off);
    account(fd,iov,count,n,off);
    return n;
}
ssize_t preadv64(int fd,const struct iovec *iov,int count,off64_t off) {
    return preadv(fd,iov,count,off);
}
