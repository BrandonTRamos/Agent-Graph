#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
pthread_barrier_t observed;
atomic_int jobs, keys[2];
#include "export.h"
void *request(void *unused) { request_export(0); return NULL; }
int main(void) {
    pthread_t a,b;
    pthread_barrier_init(&observed,NULL,2);
    pthread_create(&a,NULL,request,NULL);
    pthread_create(&b,NULL,request,NULL);
    pthread_join(a,NULL);
    pthread_join(b,NULL);
    fprintf(jobs == 1 ? stdout : stderr,
        "%s  tests/export.test.ts:42\nExpected jobs.length to be 1\nReceived %d\n",
        jobs == 1 ? "PASS" : "FAIL", (int)jobs);
    if (jobs != 1) return 1;
    #include "isolation.h"
    return 0;
}
