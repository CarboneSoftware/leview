# Leview and Microsoft Photos

How long an image takes to be on screen, and the memory of each program, measured in the same way. The README of the project
shows these numbers.

## Results

Measured on 30 December 2026. Median of 10 runs, with the lowest and the highest one.

| | Leview 1.0.0 | Photos 2608.1401.21.0 |
| --- | --- | --- |
| On screen, with the program closed | 534 ms (533 to 567) | 701 ms (684 to 718) |
| On screen, with the program waiting | 371 ms (338 to 396) | 445 ms (397 to 468) |
| Private memory with the image open | 199 MB (199 to 201) | 292 MB (291 to 292) |
| … of it in RAM | 81 MB | 99 MB (99 to 100) |
| Private memory without windows | 58 MB | 101 MB (101 to 102) |
| … of it in RAM | 12 MB | 33 MB (33 to 34) |

The computer: AMD Ryzen 7 5700G, 32 GB of memory, NVIDIA GeForce RTX 3060, a 4K screen at 175 % and Windows 11 Pro
10.0.26300. With another one the numbers change.

## What they mean

- **The image** is a JPEG of 12 megapixels (4000 × 3000), made by `cargo xtask fixtures`.
- **On screen** goes from the order to open the file until the middle of the window looks as it does at the end. The script
  looks at the screen about every 34 ms, so a time can be wrong by that much. A difference between two single runs
  smaller than that says nothing.
- **Closed** means that no process of the program is running. The file and the program are already in the cache of Windows, so
  it is not the first time after turning on the computer.
- **Waiting** is not the same in both. Leview starts with Windows and waits in the background, unless the user turns it
  off. Photos was measured 4 seconds after closing its window, when its process is still there: it was there a minute
  later too. After turning on the computer Photos was not running here, so its first image takes the time of *closed*
  and until then it uses no memory, while Leview uses its 58 MB from the start.
- **Private memory** is what only that program uses, in RAM or in the page file, with all its processes. The memory of the
  graphics card is not in it. Both windows had the same size, that of Photos (2860 × 1513 pixels), which is the larger one.

Only images were compared. Nothing here says how Leview compares with other programs for video or music.

## Repeat it

It minimises your windows, and opens and closes both programs for some nine minutes. Close Photos first, and do not use the
computer meanwhile.

```powershell
cargo xtask bench image
powershell -ExecutionPolicy Bypass -File docs/benchmarks/photos.ps1
```

If the numbers change, change them here, in `README.md` and in `pictures/compared-light.svg` and `pictures/compared-dark.svg`.
