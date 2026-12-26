# nexplorer

<p align="center">
  <img src="crates/nexplorer/symbol/nexplorer-hell.svg" width="112" alt="">
</p>

<p align="center"><b>A file manager for KDE Plasma that shows you what is in your files.</b><br>
Quick look on the space bar, panes you can split any way you like, search as you type, and undo for everything.</p>

<p align="center">
  <a href="https://github.com/DerKezorm/nexplorer/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/DerKezorm/nexplorer"></a>
  <a href="LICENSE"><img alt="License: GPL-3.0-or-later" src="https://img.shields.io/badge/license-GPL--3.0--or--later-blue"></a>
  <img alt="Desktop: KDE Plasma 6" src="https://img.shields.io/badge/desktop-KDE%20Plasma%206-1d99f3">
  <img alt="Written in Rust and QML" src="https://img.shields.io/badge/built%20with-Rust%20%2B%20Qt%206-b7410e">
  <img alt="Interface languages: English and German" src="https://img.shields.io/badge/interface-English%20%C2%B7%20German-555">
</p>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/main-dark.png">
  <img alt="A folder of photos as large thumbnails, with details, tags and a star rating of the selected photo on the right" src="docs/main-light.png">
</picture>

nexplorer is a native program: the core is written in Rust, the interface in Qt Quick with KDE's Kirigami. Colours
and font come from your Plasma settings, light or dark, and menus and window buttons share one row at the top. No
Electron, no account, no telemetry.

> [!NOTE]
> The program is young, and built and used on Arch-based systems with Plasma 6 on Wayland. Reports from other
> systems are welcome.

**Contents:** [Look](#look-without-opening) · [Arrange](#arrange-your-window) · [Find](#find) ·
[Copy and undo](#copy-move-undo) · [Photos, PDFs, archives](#photos-pdfs-archives) · [Tidy up](#tidy-up) ·
[Network and devices](#network-cloud-and-devices) · [KDE](#at-home-in-kde) · [Install](#install) ·
[Shortcuts](#keyboard-shortcuts) · [Privacy](#privacy) · [Development](#development)

## Look without opening

Press <kbd>Space</kbd> and the file opens large in a second; the arrow keys go on to the next one.

![Quick look at a photo with stars, a pick mark, rotate buttons and the camera data below](docs/quicklook-photo.png)

- **Photos** with camera, lens, exposure and date. Give stars or mark a photo for later while you go through a shoot.
- **Source code** in colour, with the same highlighting engine as Kate.
- **Tables**: Excel, OpenDocument and CSV files as a table; the text of Word and PowerPoint files.
- **PDFs** with all their pages at the side; <kbd>Ctrl</kbd> and the mouse wheel zoom in, as with pictures.
- **Videos and music**, right in the window. They also play in the information panel (<kbd>F11</kbd>) and next to the columns: point at the picture and click play.
- **Copy the text** out of a photo, a scan or a PDF: an IBAN or an address, without typing it. Pictures need Tesseract.

| Source code | A CSV file as a table |
| --- | --- |
| ![Quick look at a Python file with coloured syntax](docs/quicklook-code.png) | ![Quick look at a household budget shown as a table](docs/quicklook-table.png) |

## Arrange your window

- **Icons, details, tree, columns**, or all files of all subfolders in one list. Every folder remembers its own view.
- **Tabs and panes.** Split the window as often as you like, side by side or on top of each other, and drag tabs
  between the panes. Save an arrangement as a workspace and get it back with one click.
- **Two panes together**: go through both folders in step, copy across with one key, compare or synchronise them.
- **Group** by name, kind, size, date, rating or tag.
- **Folder icons and colours** for the folders you use most, in the list and in the sidebar.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/split-dark.png">
  <img alt="Two panes side by side, documents on the left, photos and a second tab on the right" src="docs/split.png">
</picture>

| Details with tags | Columns with a preview |
| --- | --- |
| ![Details view with coloured tag icons](docs/details.png) | ![Columns view, the last column shows a preview and details](docs/columns.png) |

**Every command in one place:** <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd> opens the command palette. Type a few
letters of what you want; it shows the shortcut as well.

![The command palette with all commands that match the word folder](docs/palette.png)

## Find

- **Results while you type**, best match first. Words in any order, accents and capitals do not matter. In your home
  folder the names come from an index in memory, so an answer takes a few milliseconds.
- **Search inside files**: text, PDF, Office, OpenDocument and epub. With Tesseract also the words in **photos and
  scans**, in the folders you choose.
- **Precise questions** as words in the search field: `content:contract type:pdf modified:1y` finds PDFs changed within a
  year that contain "contract"; `size:>100mb`, `ext:pdf,docx`, `rating:>=3` and `#tag` work the same way. The words
  work in English and German, whatever the language of the interface.
- **Smart folders** keep such a question in the sidebar and answer it anew on every click.
- **Tags, ratings and comments** are stored with the files, the way Dolphin does it, so both programs see the same.

| Search inside files | Grouped by stars |
| --- | --- |
| ![Search inside files finds five documents in different folders](docs/search.png) | ![Photos in groups: five stars, four stars](docs/groups.png) |

## Copy, move, undo

- **Undo for everything** but permanent deletion: copy, move, rename, trash, tags, rotated photos. A history shows the last steps, and a log
  keeps for 90 days what went where, on your computer only.
- **Enough space?** nexplorer checks before it copies, not when the disk is full at 90 percent.
- **Drag onto a folder and wait**: it springs open, so you reach the one inside without letting go.
- **A queue for big jobs** with pause and resume, and the progress on the taskbar icon. If the network drops, a
  transfer waits and goes on by itself.
- **Checked copies**, if you like: every file is read back and compared with the original.
- **USB sticks: done means done.** The progress ends only when the data is really on the stick. If a drive is busy,
  nexplorer names the program that is holding it.
- **Rename many files** at once with a preview: replace text, add text, number, change case, or regular expressions.
- **A shelf** in the sidebar collects files from several folders before you put them somewhere together.
- **Earlier versions** of files and folders from btrfs snapshots made by snapper, and of files from the trash: look,
  compare, bring back.

![Batch rename with a preview of twelve old and new names](docs/rename.png)

## Photos, PDFs, archives

- **Import photos** from cards, cameras, iPhone and iPad, sorted by date taken. Only what is new, every copy checked,
  and nothing on the device is changed.
- **RAW and JPEG as one photo**: shown, moved and renamed together.
- **Rotate and convert** pictures, including HEIC, AVIF, JPEG XL and WebP.
- **PDF pages**: sort, rotate, delete, pull out, join several PDFs, or make a PDF from pictures. Nothing changes until
  you save, and the old version goes to the trash.
- **Archives**: look inside like into a folder, pack and unpack, also with a password.
- **Compare** two files line by line, or two folders.

| PDF pages | Compare two files |
| --- | --- |
| ![The six pages of a PDF as thumbnails, page three selected](docs/pdf.png) | ![Two versions of a script side by side, differences in red and green](docs/compare.png) |

## Tidy up

- **The trash** tells you when things have been in it for more than 30 days. It never empties itself.
- **Clean up** shows what takes the space: the largest files, things unused for a year, duplicates, old downloads, and
  what programs can create again. You pick, and it goes to the trash.
- **Statistics** for any folder: what is in it, and what is big.
- **Rules for folders**: "invoices go to Documents, old installers to the trash". nexplorer only ever **suggests**;
  nothing moves before you agree.

![Clean up: an overview of what could be freed in the home folder](docs/cleanup.png)

| A folder with suggestions | Its rules |
| --- | --- |
| ![A bar above the downloads says that six files match the rules](docs/rules-bar.png) | ![Three rules with their conditions and targets](docs/rules.png) |

## Network, cloud and devices

- **Network drives** over SMB, SFTP and WebDAV, with passwords in your keyring. Servers nearby show up by themselves.
- **Wake a sleeping NAS**: if it does not answer, one click sends the wake-up call and connects as soon as it is there.
- **Thumbnails from a NAS** without loading whole photos: nexplorer fetches only the small picture inside each photo,
  also from HEIC and most RAW files. Off by default.
- **Search a NAS while it is switched off**: nexplorer can remember the file names of a network drive.
- **The recycle bin of a NAS**, to bring back what was deleted there.
- **iPhone and iPad** on the cable, read only, with clear steps for pairing. **Phones with KDE Connect** as well.
- **Cloud folders** of Nextcloud, ownCloud, OpenCloud, Synology Drive, Dropbox, OneDrive, Insync, MEGA, Seafile and
  mounted rclone drives are found and listed in the sidebar.

## At home in KDE

- **Your default file manager**, if you want: nexplorer asks once on first start, for folders and for Super+E. Two switches
  in the settings change it, and the same switches take it back.
- **The open and save dialog** of other programs, with tags, search and quick look, through the desktop portal. Also a
  switch, and also off by default.
- **Right-click the icon** in the taskbar or the menu for a new window, home, downloads or trash.
- **KDE service menus**, sharing with Purpose, and "show in folder" from other programs.
- **Git**: changed and new files carry a mark, the status bar names the branch.
- **A colour scheme of its own**, or the one of the system.
- **In English and German**, following your system, or as you choose in the settings.
- Protected folders open after a password prompt, without running the whole program as root.

| The save dialog | Git marks |
| --- | --- |
| ![The save dialog with sidebar, tags and file type](docs/save-dialog.png) | ![A project folder with marks for changed and new files and the branch name](docs/git.png) |

| Settings | About |
| --- | --- |
| ![The settings window](docs/settings.png) | ![The about window with source code, licence and system](docs/about.png) |

Optional, for people who run these servers themselves: drawers of [nextrans](https://github.com/DerKezorm/nextrans) in
the sidebar and sending documents to [nexpaper](https://github.com/DerKezorm/nexpaper).

## Install

### Arch Linux, CachyOS, EndeavourOS, Manjaro

Download the package from the [latest release](https://github.com/DerKezorm/nexplorer/releases/latest) and install it
from the folder you saved it to. It brings along everything nexplorer needs:

```sh
sudo pacman -U ./nexplorer-0.5.1-1-x86_64.pkg.tar.zst
```

It is for 64-bit PCs (x86_64) and an up-to-date system. To remove it: `sudo pacman -R nexplorer`.

### Build the package yourself

For the newest state of this repository; the first build takes a few minutes:

```sh
sudo pacman -S --needed base-devel git
git clone https://github.com/DerKezorm/nexplorer.git
cd nexplorer/paket
makepkg -si
```

To update later, in the same folder:

```sh
git checkout PKGBUILD && git pull && makepkg -si
```

### Other distributions

You need Plasma 6 with its development files (Qt 6 with Quick, SVG, Multimedia and WebEngine/PDF, Kirigami, KI18n,
KColorScheme, KWindowSystem, KSyntaxHighlighting), `cmake`, `extra-cmake-modules`, a C++ compiler and a current
[Rust](https://rustup.rs). Then this installs nexplorer for your user only, without root:

```sh
git clone https://github.com/DerKezorm/nexplorer.git
cd nexplorer
werkzeuge/installieren.sh
```

`werkzeuge/entfernen.sh` takes it away again. This way is used on Arch-based systems so far; if it needs a step more on
yours, please [open an issue](https://github.com/DerKezorm/nexplorer/issues).

<details>
<summary><b>Helper programs</b>: what they are for, and what is missing without them</summary>

The pacman package brings the first group along. Without one of them nexplorer still runs, only that part is missing.

| Program | For |
| --- | --- |
| `kio-fuse`, `kio-extras` | Network drives, iPhone and iPad |
| `usbmuxd`, `libimobiledevice` | Recognising and pairing iPhone and iPad |
| `libarchive` (`bsdtar`), `7zip` | Archives, archives with a password |
| `poppler`, `qpdf` | PDF thumbnails and search, PDF pages |
| `ffmpegthumbnailer`, `kimageformats`, `libheif` | Thumbnails of videos, pictures in HEIC, AVIF and JPEG XL |
| `bubblewrap` | Runs thumbnail helpers locked away from the rest |
| `udisks2`, `polkit` | Drives, protected folders |
| **Optional** | |
| `tesseract` with language data | Words in photos and scans |
| `avahi` | Finding servers nearby |
| `kdeconnect`, `purpose` | Phones, sharing |
| `libsecret` | Passwords in the keyring |
| `exiv2`, `qt6-imageformats` | Photo data when converting, WebP and TIFF |
| `ffmpeg` | Details of music and videos |

</details>

## Keyboard shortcuts

The command palette lists all of them. The ones worth knowing first:

| Keys | What |
| --- | --- |
| <kbd>Space</kbd> | Quick look |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd> | Command palette |
| <kbd>Ctrl</kbd>+<kbd>F</kbd> | Search |
| <kbd>Ctrl</kbd>+<kbd>G</kbd> | Jump to a folder |
| <kbd>Ctrl</kbd>+<kbd>1</kbd> <kbd>2</kbd> <kbd>4</kbd> <kbd>5</kbd> <kbd>6</kbd> | Icons, details, tree, columns, all subfolders |
| <kbd>F3</kbd>, <kbd>Tab</kbd> | Split, go to the next pane |
| <kbd>Shift</kbd>+<kbd>F5</kbd>, <kbd>Shift</kbd>+<kbd>F6</kbd> | Copy, move to the other pane |
| <kbd>Ctrl</kbd>+<kbd>T</kbd>, <kbd>Ctrl</kbd>+<kbd>W</kbd>, <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>T</kbd> | New tab, close it, bring it back |
| <kbd>F2</kbd> | Rename, one or many |
| <kbd>Ctrl</kbd>+<kbd>Z</kbd>, <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>Z</kbd> | Undo, history |
| <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>V</kbd> | Compare |
| <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>A</kbd> | Clean up |
| <kbd>F9</kbd>, <kbd>F11</kbd> | Sidebar, information panel |

## Privacy

nexplorer collects nothing and calls no server of its own. It talks to the network only where you ask it to: network
drives you set up, devices and servers nearby, links you click. Indexes, history and log stay in your home folder.

## Development

| Folder | What |
| --- | --- |
| `crates/nex-core` | Everything without an interface: reading and watching folders, jobs, undo, search, rules, archives. With tests. |
| `crates/nexplorer` | The program: Rust models in `src/`, the interface in `qml/`, the parts that need Qt or KDE directly in `cpp/`. Joined with [cxx-qt](https://github.com/KDAB/cxx-qt). |
| `paket` | The pacman package and the files for the desktop portal |
| `werkzeuge` | Install, remove, package, icons |

```sh
cargo run --release -p nexplorer   # build and start
cargo test --workspace             # all tests
```

Names and comments in the code are German, and so are the texts of the interface in it; every other language is one
gettext file in `crates/nex-core/sprachen`. For a new one, copy `en.po`, translate the right-hand sides and add the file
to the list in `crates/nex-core/src/sprache.rs`. `werkzeuge/texte.py` brings the files up to date with the code, and a
test names every text that is missing. Bug reports and ideas are welcome in the
[issues](https://github.com/DerKezorm/nexplorer/issues), in English or German; for security problems see
[SECURITY.md](SECURITY.md).

## License

[GPL-3.0-or-later](LICENSE). The icons in the interface are from [Lucide](https://lucide.dev)
([ISC licence](crates/nexplorer/symbole/LIZENZ-lucide.txt)). All libraries are listed in the program under
*Help › About nexplorer*.

The folders, documents and landscapes in the pictures are made up.
