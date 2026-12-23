# ctop

A lightweight, htop-like system monitor for the Windows console, made to cost the system as little as possible.

![ctop with sample data: processor bars, history graphs and the process list](docs/list.png)

## What it shows

- **CPU**: the load of every core, split into kernel time (red, at the bottom) and user time (green), with p or e by
  each core on processors with performance and efficiency cores, the average clock speed in GHz and, where Windows
  measures it, the power the processor draws in watts.
- **Memory**: physical memory in use and, darker above it in the graph, memory that Windows fills with recently used
  files and gives back as soon as a program needs it.
- **Disk and network**: bytes read and written by the physical disks, received and sent by the physical network
  adapters.
- **History**: graphs of the CPU, RAM, disk and network over time. When the console is too small for them, bars of the
  CPU and RAM load take their place.
- **System**: the time, the uptime, the free space of each fixed drive, yellow from 20% of the drive down and red from
  10%, the battery on computers with one, and the effective power mode, green when it saves energy, warm when it
  favours performance and red under the classic High performance plan.
- **Processes**: PID, name, CPU share, memory, disk rate, threads, user and command line, as many as fit, as a list or
  as a tree of the processes under the ones that started them; all of them, only yours or only those of the system and
  other accounts, filtered by name if you like. The disk rate counts all I/O a process transfers, as Task Manager
  does. The totals of processes and threads are in the system line.

Numbers that went up since the last sample show in orange, those that went down in blue, as on a stock ticker. A
process that started since the last sample has its name in green; one that ended stays on the list for one more sample,
its name in red.

The layout adapts to the size of the console: the cores go into as many columns as fit, the graphs into one row of
four or two rows of two, and as the width shrinks the process list leaves out the command line, then the user, the threads,
the PID, the disk and the memory.

The same processes as a tree, with one selected:

![ctop with sample data: the process tree with a selected process](docs/tree.png)

## Keys

| Key           | Action                              |
|---------------|-------------------------------------|
| `c`           | Sort processes by CPU (the default) |
| `m`           | Sort processes by memory            |
| `d`           | Sort processes by disk              |
| `t`           | Switch between the list and the tree; in the tree, children are sorted under their parent |
| `u`           | Show all processes, only yours (elevated ones too), or only those of the system and other accounts |
| `/`           | Filter processes by name: type part of it, `Enter` keeps the filter, `Esc` clears it |
| `+` / `-`     | Sample more or less often: 0.5, 1, 1.5 (the default), 2, 3, 5 or 10 s |
| `↑` `↓` `PgUp` `PgDn` `Home` `End` | Select a process and scroll the list; the selection follows the process as the list changes order |
| `k`           | End the selected process, after you confirm with `y` |
| `[` / `]`     | Lower or raise the priority of the selected process, from Low up to High |
| `q`, `Esc`, `Ctrl+C` | Quit (`Esc` clears the filter first, then the selection, if there is one) |

## Footprint

ctop runs at below-normal priority with EcoQoS, so Windows may run it on efficiency cores at a low clock. It samples
with a few system calls, redraws only the lines that changed, writes each frame to the console at once and sleeps
between samples. On a 24-thread machine, sampling every 1.5 s, it took about 0.01% of the CPU, under 2 MB of private
memory and one thread; the executable is about 240 KB and needs nothing but Windows itself.

## Requirements

- A recent Windows 10 or Windows 11 (tested on Windows 11), in Windows Terminal or the classic console; it draws with
  VT sequences.
- No administrator rights: the disks are read through `IOCTL_DISK_PERFORMANCE` with no access rights asked for.
  Command lines of processes that refuse even limited queries stay blank, and so does the user of services and other
  accounts' processes, which Windows does not reveal to a user without administrator rights; they count as the
  system's.

## Download

`ctop.exe` of every version is on the [releases page](https://github.com/camled/ctop/releases).

## Building

```powershell
cargo build --release
```

The executable is `target\release\ctop.exe`. Its only dependency is [`windows-sys`](https://crates.io/crates/windows-sys).

## License

[MIT](LICENSE)
