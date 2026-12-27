# How Optimalloc works

This is for people who want to understand the allocator or change it. The numbers here are the ones in the code.

## The memory

At the start, Optimalloc reserves one long range of addresses, 256 GiB. Addresses cost nothing until they are used. The range
is cut into **slices** of 64 KiB, and everything is made of slices:

- A **page** is one, two or four slices with blocks of one size, for requests up to 32 KiB.
- A **run** is a row of slices for one larger block, up to 1 GiB.
- A block above 1 GiB gets a mapping of its own from Linux.

There are 85 sizes for blocks in pages: steps of 8 bytes up to 128, and then eight steps for each doubling. So at most an
eighth is wasted. Five more sizes are 64 bytes above 1, 2, 4, 8 and 16 KiB, as many programs put a few words in front of
a buffer of a round size. A program tells Optimalloc the size of a block when it frees it, or Optimalloc looks up its slice. So no
block needs a header.

The notes about pages and blocks stand in tables of their own, in front of the slices and with a gap between. A write past
the end of a block can't reach them.

## The usual way

Each thread has a **heap**, and in it a **stack** for each size. A stack is an array with addresses of free blocks.

- `alloc` takes the address on top.
- `free` compares two tags, the one of the slice and the one of the stack. They are equal when the block has this size and
  belongs to this thread. Then the address goes on top.

A block that was just freed is the next one to go out, and it is still in the cache of the processor.

When a stack is empty, it is filled from a page. When it is full, the older half goes back to the pages. Each page has a
bit for every block that says whether it is free, and these bits are outside of the page. **Nothing is written to a free
block.** That has three good sides: a write after a free can't mislead the allocator, a free need not fetch the block into
the cache, and memory that was never used stays untouched.

A stack begins with 16 places and grows when a program runs it empty and full in turns. A thread that does little keeps
little.

## The way home

A block can be freed by another thread than the one that allocated it. Then it goes home:

1. The thread that frees it writes its address into a **message** for the owner. A message has room for 62 addresses.
2. When the message is full, or holds 16 KiB of blocks, it goes into the owner's inbox with one atomic step.
3. The owner reads its mail when one of its stacks is empty or full, only a few messages at a time, so that no request takes
   long. A thread that falls behind reads more each time.

We tried to let the other thread keep the block and use it again. That looked good in tests, and bad in a real program with
33 threads: the long-lived blocks of its main thread ended up in the pages of all others, and those pages could not go back.

Empty messages do not go home. They wait on a pile for any thread, as their owner may sleep for good.

## Memory goes back

- Slices that stay free for 100 to 200 ms go back to Linux, for at most 0.5 ms within one request.
- When half of that is needed again within 50 ms, Optimalloc waits twice as long the next time, up to 800 ms. After others it
  waits half as long. So a program that does something every 200 ms does not fetch the same memory each time.
- When one request brings more new memory than all that waits, the waiting memory goes back first. A table that doubles
  would otherwise hold all its old copies at the peak.
- `give_back_all` also returns the holes between blocks that are in use, up to 64 of them in one call to Linux.

There is no thread in the background. All of this happens inside requests, so a program that does nothing also gives
nothing back. It can call `give_back_all` before it goes to sleep.

## Huge pages

Linux can map 2 MiB at once, which makes large memory faster. But a huge page takes all of its 2 MiB, even when little of
it is used. So only these get them:

- a thread with 4 MiB of full pages,
- blocks from 4 MiB on.

Before a part of a huge page goes back, Optimalloc splits it. Otherwise Linux keeps all of it and still reports the part as
returned. When Linux takes longer than a millisecond to find a huge page, Optimalloc asks for none for a second.

## Large blocks in the cache

Blocks of 2 KiB and more often start at the same places of the cache and push each other out. So the first block of each
page stands a little further in, by 64 bytes more from page to page. That can cost a page its last block, so a thread stops
doing it when its pages have 32 MiB.

## Threads that end

A thread that ends reads its mail and leaves its heap for the next one. Eight such heaps keep their pages, so that new
threads begin fast. `fork` is safe: the child starts with all locks free.

## Where to look

| File | What is in it |
| --- | --- |
| `src/lib.rs` | What a program calls |
| `src/size.rs` | Which size a request gets |
| `src/heap/mod.rs` | The stacks, `alloc` and `free` |
| `src/heap/pages.rs` | Pages and their bits |
| `src/heap/mail.rs` | Messages between threads |
| `src/heap/runs.rs` | Slices for pages, and the last freed runs |
| `src/heap/rest.rs` | Tidying up |
| `src/region/mod.rs` | The range of addresses and its slices |
| `src/region/clock.rs` | When memory goes back |
| `src/region/huge.rs` | Huge pages |
| `src/region/heaps.rs` | Heaps of threads that ended |
| `src/sys.rs` | Calls to Linux, and the lock |
| `src/c.rs`, `c/` | What the C library needs, and the library |

A comment that begins with `Caller:` says what must be true before you call a function.
