# Get this Violet OS onto your phone

This is **Violet OS, version 29 in work**, with the design by [Leanderlorenzo](https://github.com/Leanderlorenzo): a camera, tiles you move with a finger, the liquid top edge, a control center you put together yourself, the OS Store, Time Machine and a new page for Violet. See it live, with every design to try: **[the design canvas](https://leanderlorenzo.github.io/violet-os-canvas/)**.

There is no file to download and tap. A phone only takes a system signed with a key it knows, and the phone's own firmware may not be passed on. So your Mac builds it once and signs it for your phone.

## What you need

- **Moto G Play 2024**, exactly XT2413-2 (RETUS, "fogona"), that **already runs VioletOS**. A phone still on Android has to be set up first: [guided setup](docs/fogona-factory-and-repair.md#new-dedicated-units). That erases it.
- A Mac with Apple silicon, a USB cable, and about 40 GB of free room.
- A backup of anything on the phone you cannot lose.

## Let your coding agent do it

Open Claude Code or Codex in an empty folder, connect the phone, and paste this:

> Clone https://github.com/Leanderlorenzo/violet-os and read GET-VIOLET-OS.md, AGENTS.md and targets/moto-g-play-2024/README.md. Prepare this Mac, build the Moto G Play 2024 image with VIOLET_SYSTEM_VERSION set to the version my phone runs, and check that my phone is an XT2413-2. Start it from memory first with ./violet-moto trial and let me look. Install it only after I say yes, keep my data, and never erase or reset anything.

## By hand

1. **Get the code**

   ```sh
   git clone https://github.com/Leanderlorenzo/violet-os.git
   cd violet-os
   ```

2. **Prepare the Mac:** the tools in the [README](README.md#run-it-on-the-mac), then once `make qemu-image`.
3. **Get the phone's firmware:** the 4.8 GB factory ZIP and its extractors, step by step in the [board guide](targets/moto-g-play-2024/README.md#factory-zip-and-extracted-firmware).
4. **Set the version** to the one your phone shows under Settings, Software update (a lower one is refused):

   ```sh
   export VIOLET_SYSTEM_VERSION=21
   ```

5. **Try it.** With the phone in Fastboot, this starts it from memory. Nothing is written, and a restart brings your own system back.

   ```sh
   ./violet-moto trial
   ```

6. **Install it.** Apps, files, Wi-Fi and the pairing with your Mac stay.

   ```sh
   ./violet-moto flash --apply
   ```

**No phone?** `make emulator` runs it in a window on the Mac.

## Good to know

- After installing you are on your own build and no longer on the official track. [How to go back](docs/developing-on-your-violet.md).
- This is the version installed on Leanderlorenzo's own Moto G Play 2024 on 29 December 2026: version 28 and the finished parts of version 29, with the **camera**, Bluetooth headphones and 3D graphics. Its defaults are the ones it is used with: light, and Violet's button as a drop.
- It is work in progress. The camera is new: it shows its picture on that phone, but not everything in it has been tried. Known: the keyboard's small menu can stay open after a tap in Settings.
- It has not been installed on other people's phones. Once, a first start from memory did not come up and the cause is not known; nothing had been written, and a restart brought the old system back. So try it from memory first.
- Not an official VioletOS release. It is based on [Immortal-Protocols/VioletOS](https://github.com/Immortal-Protocols/VioletOS), MIT licence, taken from its commit `58f01a0b9`. The history before that is there.
