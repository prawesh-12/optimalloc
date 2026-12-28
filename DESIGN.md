# How optimalloc works

## Words you need

| Word | Meaning |
| --- | --- |
| **Address** | The number of a place in memory |
| **Thread** | One worker inside a program. A program can have many threads that run at the same time. |
| **Lock** | A rule that lets only one thread in. The others wait. |
| **Cache** | A small and very fast memory inside the processor. It holds what was used a moment ago. |
| **KiB, MiB, GiB** | 1 KiB is 1024 bytes. 1 MiB is 1024 KiB. 1 GiB is 1024 MiB. |

## What does a memory allocator do?

A program needs memory for everything it stores. Think of a name, a list or a picture.

The program asks for memory with `alloc`. It gives the memory back with `free`. One piece of memory is called a **block**.

Linux can give memory to a program. This is slow. Linux also gives at least 4 KiB each time. That is far too much for a short
name.

A memory allocator solves both problems. It takes a lot of memory from Linux at once. Then it cuts this memory into small
blocks.

![The program on the left asks Linux every time. The program on the right asks optimalloc.](assets/design/why.png)

## The big picture

optimalloc has two parts. They are the heap and the region.

![Every thread has a heap. All heaps use one region. The region gets its memory from Linux.](assets/design/overview.png)

A **heap** is a supply of free blocks. Every thread has its own heap. Taking a block from it is fast because no other thread uses
this heap.

The **region** holds the memory for all heaps. A heap asks the region for more memory when it runs out. The region has a lock
because all threads share it. A thread may have to wait here. This is rare because most requests never reach the region.

## Where does the memory come from?

optimalloc reserves 256 GiB of addresses when the program starts. This is the region. An address costs nothing until the
program uses it.

![The region has metadata, a gap and many slices.](assets/design/layout.png)

The region is cut into **slices**. One slice is 64 KiB. optimalloc uses slices in two ways:

- A **page** holds many small blocks. All blocks in a page have the same size. A page has 1, 2 or 4 slices.
- A **run** holds one large block.

Blocks up to 32 KiB live in a page. Larger blocks get a run.

optimalloc also keeps notes about every slice. These notes are the **metadata**. They say who owns a slice and which blocks are
free.

The metadata is stored in front of the slices. A program that writes past the end of its block moves away from it. There is also an
empty **gap** in between. A program that writes in front of the first slice hits the gap and stops.

## Which size does a block get?

All blocks in a page have the same size. So optimalloc rounds every request up to the next size.

![A request for 100 bytes gets a block of 104 bytes.](assets/design/classes.png)

A request for 100 bytes gets a block of 104 bytes. The other 4 bytes stay unused.

Small sizes are 8 bytes apart. Large sizes are further apart. The unused part is about one eighth of the block or less.

## Which blocks are free?

Every page has a **bitmap**. The bitmap has one bit for each block. The bit is 1 when the block is free.

![The page has used blocks and free blocks. The bitmap below shows a 1 for each free block.](assets/design/page.png)

Blocks 10 to 13 were never used. Their bit is 0. optimalloc only remembers that the unused part starts at block 10.

Other allocators often write their notes into the free blocks. That is a risk. A program with a bug can write to a block that it
already freed. This would destroy the notes. optimalloc keeps its notes in the bitmap where such a bug does not reach them.

## How does a thread get a block?

Reading the bitmap for every request is too slow. So every heap has a **stack** for each block size. A stack is a small pile of
free blocks.

![alloc takes the top block. free puts it back on top.](assets/design/stack.png)

- `alloc` takes the top block.
- `free` puts a block on top.

The top block was used a moment ago. It is probably still in the cache. This makes it fast to use again.

An empty stack gets new blocks from a page. A full stack gives half of its blocks back to their pages.

## What happens when a block is freed?

One thread can free a block that belongs to another thread. So `free` first checks the owner.

![free asks one question. Is it my block?](assets/design/free.png)

Each slice has a number that stands for its owner and its block size. The number is called a **tag**. Each stack has a tag too.
`free` compares the two tags. Equal tags mean that the block goes on this stack.

## How does a block get back to its owner?

Imagine that thread B frees a block of thread A. The block must go back to A.

Sending blocks one by one is slow. So thread B collects them first.

![Thread B collects blocks in a message. It sends the message to thread A.](assets/design/remote.png)

1. Thread B writes the addresses of the blocks into a **message**. One message has room for 62 addresses.
2. Thread B sends the full message to the inbox of thread A.
3. Thread A opens its inbox when one of its stacks is empty or full.
4. Thread A puts the blocks on its stacks.
5. The empty message can be used again by any thread.

Thread B could also keep the block. An earlier version did this. It was faster in small tests. But it used more
memory in a real program with 33 threads. Blocks that were still in use were spread over many pages. A page can only go back to
Linux when all of its blocks are free. So many pages had to stay.

## When does memory go back to Linux?

Other programs also need memory. So optimalloc returns the memory that nobody uses.

It does not return the memory at once. The program may need it again a moment later. Getting it back from Linux is slow. So
optimalloc waits.

![A free slice waits two times before it goes back to Linux.](assets/design/purge.png)

A free slice waits for 100 to 200 ms. The program can use the slice again during this time. That is fast.

The slice goes back to Linux when nobody needed it.

Some programs need their memory again and again. optimalloc notices this and waits longer. One wait in the picture can then
grow from 100 ms to 800 ms.

optimalloc has no thread of its own. It does this work when the program calls `alloc` or `free`. A program that does nothing
also returns nothing. It can call `give_back_all` before it goes to sleep.

## What are huge pages?

Linux has its own pages. They are not the pages of optimalloc. A **Linux page** is a piece of 4 KiB.

The processor keeps a list of all Linux pages. It must look into this list to find a piece of memory. Many pages mean many
lookups.

Linux also has **huge pages** of 2 MiB. One huge page needs only one lookup.

![Small pages take only the memory that is used. A huge page always takes 2 MiB.](assets/design/huge.png)

A huge page always takes 2 MiB. It does so even when the program uses only a small part.

So optimalloc uses huge pages only for large data:

- A thread gets them when it has filled 4 MiB of pages.
- A block gets them when it has 4 MiB or more.

## What is cache coloring?

Every address has a fixed place in the cache. Addresses that are 4 KiB apart often share the same place. They push each other
out.

Large blocks have this problem. The first block of every page would share one place. So optimalloc moves the first block a
little in each page.

![Every page starts its first block 64 bytes later than the page before.](assets/design/coloring.png)

This is called **cache coloring**. optimalloc uses it for blocks above 1 KiB.

## What happens when a thread ends?

![The heap waits after its thread ends. A new thread takes it.](assets/design/threads.png)

The heap stays. The next new thread takes it and can start at once.

Other threads can still send blocks to a waiting heap. The running threads look for these blocks about every 100 ms and free
their memory.

## What does optimalloc do badly?

- **Sleeping threads keep memory.** Only the owner can empty its inbox. A sleeping owner cannot do this.
- **Sharing is slow.** Other allocators are faster when threads often free blocks of each other. The tests `sh6bench` and
  `xmalloc` in [the results](BENCHMARKS.md) show this.
- **Large alignment needs space.** A block that is aligned to 8 KiB or more takes at least 64 KiB.

## Special cases

- **Very large blocks.** A block above 1 GiB does not use the region. It comes directly from Linux. A block that is aligned to more
  than 64 KiB does the same.
- **Extra sizes.** There are extra sizes for 1, 2, 4, 8 and 16 KiB plus 64 bytes. Programs often add a small header to a buffer of
  such a size.
- **No header.** A block does not store its own size. Rust tells `dealloc` the size. The C library finds it in the metadata.
- **Writing to a free block.** optimalloc does this in two rare cases. The first case is a lack of memory for a message. The second
  case is a thread that frees a block while it ends. The block then goes into the inbox without a message.
- **Time limit.** One request spends 0.5 ms or less on returning memory.
- **Growing tables.** A large request can need more new memory than all waiting slices have. The waiting slices then go back first.
  This keeps the peak low.
- **Splitting huge pages.** optimalloc splits a huge page before it returns a part of it. Linux might keep the whole page otherwise.
- **Slow huge pages.** Linux may need more than 1 ms to find a huge page. optimalloc then stops asking for 1 second.
- **Coloring ends.** A heap with 32 MiB of pages stops using cache coloring. Its data does not fit into the cache anyway.
- **Waiting heaps.** Eight waiting heaps keep their pages. All others return them.
- **Fork.** `fork` makes a copy of the program with only one thread. optimalloc takes its lock before the copy and opens it again
  after the copy. The lock would stay closed in the copy if another thread held it.
- **Old Linux versions.** Linux before 6.17 can lose memory when `mremap` fails. So `realloc` copies large blocks there and does not
  move them.

## Where is the code?

| File | What is inside |
| --- | --- |
| `src/lib.rs` | The functions that a program calls |
| `src/size.rs` | Block sizes and cache coloring |
| `src/heap/mod.rs` | Heaps and stacks with `alloc` and `free` |
| `src/heap/pages.rs` | Pages and bitmaps |
| `src/heap/remote.rs` | Messages between threads |
| `src/heap/runs.rs` | Runs that a thread keeps for later |
| `src/heap/purge.rs` | Emptying a heap |
| `src/region/mod.rs` | The region with its slices and metadata |
| `src/region/purge.rs` | Returning memory to Linux |
| `src/region/huge.rs` | Huge pages |
| `src/region/heaps.rs` | Heaps of ended threads and `fork` |
| `src/sys.rs` | Calls to Linux and the lock |
| `src/c.rs` and `c/` | The C library |
