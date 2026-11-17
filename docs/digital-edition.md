# Prep Stick digital edition

The digital edition lets you make your own Prep Stick on a USB drive you already have. You download two files, plug in an empty drive, and Prep Stick Maker puts everything on it. The finished stick is the same as one we ship.

## What you need

- A computer running Windows, macOS or Linux.
- An empty USB drive of at least 64 GB, formatted as **exFAT**. A USB 3 drive is much faster.
- The two files from your download links:
  - **Prep Stick Maker** for your computer (`Prep Stick Maker.exe` on Windows, `Prep Stick Maker.app` on a Mac, `prepstick` on Linux).
  - **The Prep Stick file** (`PrepStick-<version>.prepstick-update`, about 5 GB).

Download links expire after a while. Download both files soon after you buy, and keep a copy: you can use them again to make another stick.

## Make the stick

1. Put both files in the same folder.
   - On a Mac, make a new folder in Finder (in Documents, for example) and drag **Prep Stick Maker.app** and the Prep Stick file into it together. If you open the app straight from Downloads, macOS may run it from a hidden copy that can't see the Prep Stick file; the page then tells you to move them.
   - On Linux, make Prep Stick Maker runnable first: right-click `prepstick`, open **Properties**, and turn on **Allow executing file as program**. Or run `chmod +x ~/Downloads/prepstick` in a terminal.
2. Plug in the USB drive.
3. Double-click Prep Stick Maker. A page opens in your browser. It runs only on this computer and sends nothing anywhere.
4. Pick the drive and press **Use this drive**. Prep Stick checks the file and the drive, then shows the space it needs.
5. Press **Install**. Leave the drive in until the page says it is done. This takes a while: it writes several gigabytes.
6. Eject the drive.

To start Prep Stick, plug the drive into any computer, open it, and double-click **Start Prep Stick.exe** on Windows, **Prep Stick.app** on a Mac, or **start-linux.sh** on Linux. The drive's `README.txt` has more.

## If the drive is refused

The page says why under each drive.

- **FAT32.** FAT32 can't hold files over 4 GB. Reformat the drive as exFAT. This erases everything on it.
  - Windows: open File Explorer, right-click the drive, choose **Format**, pick **exFAT** as the file system, then press **Start**.
  - Mac: open Disk Utility, choose **View**, then **Show All Devices**, select the drive, press **Erase**, pick **ExFAT** as the format and **Master Boot Record** as the scheme, then press **Erase**.
  - Linux: open Disks, select the drive, choose **Format Partition**, pick **Other**, then **exFAT**.
- **Other files on it.** Prep Stick installs only onto an empty drive, so it never writes over your files. Copy them somewhere else and erase the drive, or use another drive.
- **Too small.** Use a larger drive.
- **Already holds Prep Stick.** To update it, see "Updates" below.

NTFS and APFS drives work, but the page warns you: a Mac can't write to NTFS, and Windows and Linux can't read APFS. exFAT works everywhere.

## If it stops

If the drive is pulled out or the computer sleeps, start Prep Stick Maker again and pick the same drive. It goes on from where it stopped.

## From a terminal (macOS and Linux)

```
prepstick --install --stick-root <drive> <Prep Stick file>
```

For example `"Prep Stick Maker.app/Contents/MacOS/prepstick" --install --stick-root /Volumes/USB PrepStick-1.7.0.prepstick-update` on a Mac, or `./prepstick --install --stick-root /media/you/USB PrepStick-1.7.0.prepstick-update` on Linux. On Windows, use the page: Prep Stick Maker prints nothing in a terminal there.

## Updates

A stick you made updates like any other: download the newest Prep Stick file, leave it in your Downloads folder or copy it onto the stick, and start Prep Stick from the stick. It offers the update.

## Add-ons

The download page also has add-on files (the Large model, Full Wikipedia, map regions). Make the stick first. Then leave the add-on file in your Downloads folder or copy it onto the stick, and start Prep Stick from the stick: it offers the add-on. Prep Stick Maker itself installs only the main Prep Stick file.

## Sharing

You may give the files to family and friends. Prep Stick never checks a license and never goes online. The models and the library are open licensed; their licenses are in the `licenses/` and `library/` folders on the stick.
