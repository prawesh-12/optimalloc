/* A window that draws 60 frames, each into 8 MB that it allocates, fills and frees.
   frame 1 lets the allocator use huge pages, and frame 0 turns them off for the process, so that all have the same.
   Prints the first, the middle and the slowest frame in milliseconds. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/prctl.h>
#include <time.h>

#define FRAMES 60
#define BYTES (8 << 20)

static double now(void) {
    struct timespec time;
    clock_gettime(CLOCK_MONOTONIC, &time);
    return time.tv_sec * 1e3 + time.tv_nsec / 1e6;
}

static int by_size(const void *a, const void *b) {
    double x = *(const double *)a, y = *(const double *)b;
    return (x > y) - (x < y);
}

int main(int count, char **words) {
    double took[FRAMES], first;
    if (count > 1 && words[1][0] == '0')
        prctl(PR_SET_THP_DISABLE, 1, 0, 0, 0);
    for (int frame = 0; frame < FRAMES; frame++) {
        double began = now();
        char *pixels = malloc(BYTES);
        if (!pixels)
            return 1;
        memset(pixels, frame, BYTES);
        __asm__ volatile("" : : "r"(pixels) : "memory");
        free(pixels);
        took[frame] = now() - began;
    }
    first = took[0];
    qsort(took, FRAMES, sizeof *took, by_size);
    printf("%.3f\t%.3f\t%.3f\n", first, took[FRAMES / 2], took[FRAMES - 1]);
    return 0;
}
