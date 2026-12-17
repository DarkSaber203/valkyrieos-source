# ValkyrieOS real-hardware checklist (step 6)

Work through this at the machine and mark each line **Pass**, **Fail** or **Skip** (if the machine
doesn't have that hardware). For every Fail, write one line about what you saw. A photo of the screen
is often the quickest way to show it. Nothing on this list has been run on real hardware yet; until
now ValkyrieOS has only run in a virtual machine.

## Ground rules

- **Use the live USB only.** Running from the USB doesn't touch the internal disks. Don't open the
  installer on this laptop. "Erase disk" erases whatever disk is chosen, and the internal one is
  the default.
- An install test (section J) goes **only** to a spare drive you're happy to wipe. With the laptop's
  internal disk, leave section J out.
- **Turn Secure Boot off** in the firmware setup first. The ISO's boot loader isn't signed, so with
  Secure Boot on the machine refuses to start it. Turn it back on after testing if you use Windows
  or another system that wants it.
- Keep the laptop on its charger except in the battery test.

## Disk security (needs an install, so only a spare drive or a computer you may wipe)

Back up first, and find the BitLocker recovery key if Windows is on the computer. Details: `docs/security-setup.md`.

- [ ] The installer's Disk security page names Secure Boot, the TPM and Windows correctly
- [ ] The blue screen appears at the first restart, and the built-in keyboard works in it
- [ ] The passphrase prompt shows the logo and a box, not text; also with an external keyboard
- [ ] The Security window opens after signing in, and its button reaches the firmware settings
- [ ] With Secure Boot on, ValkyrieOS starts (write down the laptop's model and firmware version)
- [ ] Automatic unlocking works after a restart, after a cold start, and after a kernel update
- [ ] After a firmware update: passphrase asked once, and setting it up again works
- [ ] The recovery key opens the disk
- [ ] Setup Mode: what the firmware calls it, and whether "Put in the keys" works
- [ ] Windows still starts with Secure Boot on, from the boot menu and from the firmware

## Before you start

**Write the USB stick.** This wipes the stick. On your current system:

```
lsblk -d -o NAME,SIZE,MODEL,TRAN      # note the list
# plug in the stick, then run it again: the new line (TRAN = usb) is the stick, e.g. sdb
sudo dd if=out/valkyrieos-2026.12.09-x86_64.iso of=/dev/sdX bs=4M status=progress oflag=sync
```

Replace `sdX` with the stick's name. Check it twice: `dd` to the wrong name destroys that disk.

**A second USB stick for logs** (optional, but it makes Fails much easier to fix). Any stick with a
normal FAT or exFAT file system will do.

**About the machine.** Fill in:

| | |
|---|---|
| Make and model | |
| CPU | |
| Graphics (all GPUs) | |
| Screen(s), resolution | |
| Wi-Fi / Bluetooth chip | |

Once the live system is up, this command lists the chips and their drivers (section K saves it):
`lspci -k; lsusb`

## A. Boot

| # | Test | How | Pass when | Result |
|---|---|---|---|---|
| A1 | USB boots | Firmware boot menu (often F12, F11, F8 or Esc at power on), choose the USB stick (UEFI) | The ValkyrieOS boot menu appears (normal, safe graphics, with speech) | |
| A2 | Gets to the desktop | Pick the first entry and wait | Desktop, dock and Welcome appear within about 2 minutes | |
| A3 | Screen | Look at the desktop | Right resolution, sharp, no flicker or tearing when moving windows | |
| A4 | Keyboard and touchpad/mouse | Type in Quick Search (Super+K), move the pointer | Both work | |

If A2 fails: take a photo of the last screen and note how long you waited. The live system has no
text login to fall back on (the live user has no password), so a photo is the evidence. Then
restart and pick **ValkyrieOS (x86_64, UEFI) safe graphics** in the boot menu. It leaves the
graphics driver out and draws in software: slower, one fixed resolution, and in the VM some small
areas of the screen were sometimes not updated. Note whether that entry gets to the desktop; the
B tests are meaningless in it, but the other sections can be tried.

## B. Graphics

| # | Test | How | Pass when | Result |
|---|---|---|---|---|
| B1 | Right driver | Terminal (Super+Enter): `lspci -k \| grep -A3 -E "VGA\|3D\|Display"` | "Kernel driver in use" is `amdgpu`, `i915`/`xe` or `nvidia` | |
| B2 | Smooth desktop | Open the overview (Super+W), Alt+Tab, drag windows | Smooth animations, no stutter | |
| B3 | Video | Firefox: play a YouTube video fullscreen for a minute | Smooth, with sound, no tearing | |
| B4 | NVIDIA only | Same as B2 and B3 on an NVIDIA machine | No flicker or black windows (known risk; see `odin-wm/README.md`) | |
| B5 | Two GPUs (hybrid laptop) | Look at the screen and B1 | The built-in screen works. Note which GPU drew it | |

## C. Second screen (skip if none)

| # | Test | How | Pass when | Result |
|---|---|---|---|---|
| C1 | External screen | Plug in HDMI/DisplayPort/USB-C | It lights up with the desktop within a few seconds | |
| C2 | Settings | Settings (Super+I) → Displays | Both screens listed; changing arrangement or resolution works | |
| C3 | Unplug | Unplug it | Windows move back to the laptop screen; nothing crashes | |

## D. Input

| # | Test | How | Pass when | Result |
|---|---|---|---|---|
| D1 | Tap to click and scroll | Tap the touchpad; scroll with two fingers in Files | Both work, scroll direction feels right | |
| D2 | Workspace swipe | Open a window. Three-finger swipe left, then right | Moves to workspace 2 and back; the number shows on screen | |
| D3 | Overview swipe | Three-finger swipe up | Overview opens | |
| D4 | Brightness keys | Fn + brightness keys | Screen gets brighter/darker with an on-screen indicator | |
| D5 | Volume keys | Volume up/down/mute keys | Indicator shows; level changes | |
| D6 | Keyboard backlight (if any) | Its key | Turns on/off | |
| D7 | Shortcuts | Super+E (Files), Super+Space (apps), Super+Left/Right (snap) | Each does what it says | |

## E. Network

| # | Test | How | Pass when | Result |
|---|---|---|---|---|
| E1 | Wi-Fi list | Click the clock area → Quick Settings → Wi-Fi tile, or Settings → Network | Networks are listed (not "Not available") | |
| E2 | Connect | Pick your network, enter the password | Connected; a web page opens in Firefox | |
| E3 | Ethernet (if a port) | Plug in a cable | Connected without doing anything | |
| E4 | Wi-Fi off/on | The Wi-Fi tile | Turns off and back on, reconnects | |

## F. Sound and camera

| # | Test | How | Pass when | Result |
|---|---|---|---|---|
| F1 | Speakers | Play a video | Sound from the speakers; volume slider in Quick Settings works | |
| F2 | Headphones | Plug in headphones (jack or USB) | Sound moves to them; back to speakers when unplugged | |
| F3 | Microphone | Settings → Sound, speak | The input level moves | |
| F4 | Bluetooth | Quick Settings → Bluetooth tile, pair headphones or a phone | Pairs; Bluetooth headphones play sound | |
| F5 | Webcam | Open a site that uses the camera (e.g. webcamtests.com) | Picture appears | |

## G. Power

| # | Test | How | Pass when | Result |
|---|---|---|---|---|
| G1 | Battery shown | Look at the dock/Quick Settings | Battery percentage shows and matches; charging is shown on the charger | |
| G2 | Power modes | Quick Settings → power mode tile, switch modes | Changes without an error | |
| G3 | Suspend by lid | Close the lid for 30 seconds, open it | Wakes to the lock screen or desktop; screen, Wi-Fi, sound and touchpad still work | |
| G4 | Suspend from menu | Super+Esc → Suspend, wake with a key | Same as G3 | |
| G5 | Battery life (optional) | Unplug, normal use for 30 minutes | Note the percentage used | |
| G6 | Shut down | Super+Esc → Shut down | Turns off fully within about 30 seconds | |

## H. Desktop features never tried outside the VM

| # | Test | How | Pass when | Result |
|---|---|---|---|---|
| H1 | Screenshot then edit | Super+Shift+A, drag an area | The editor opens with that area; Copy then paste into a chat or document works | |
| H2 | Screen recording | Super+Shift+R, drag an area, wait 5 s, Super+Shift+R again | A video file appears (Videos folder) and plays | |
| H3 | Screen sharing | Start a call in a browser (e.g. Google Meet or Jitsi) and share the screen | The other side (or the preview) sees the screen | |
| H4 | Clipboard | Copy text in one app, Super+V | It is in the clipboard history; pasting works | |
| H5 | Lock and unlock | Super+L, then unlock (live user: skip unlock; see note) | Lock screen appears. On an installed system the password unlocks | |
| H6 | Steam (optional) | Install and open Steam, start a small game | Game runs; Super+H shows the performance overlay | |
| H7 | Chinese/Japanese/Korean input (optional) | Settings → Keyboard → turn one on, then type in a text field | The input method pops up and enters characters | |
| H8 | Screen reader (optional) | Super+Alt+S | Orca speaks; Super+Alt+S again turns it off | |
| H9 | Fingerprint after suspend (if enrolled) | Lock with Super+L, close the lid for 30 seconds, reopen, then touch the sensor | Finger unlock works after resume; if it does not, note whether restarting `fprintd.service` restores it | |

Note for H5: the live user has no password, so the lock screen can't be unlocked by typing one.
That was already seen in the VM and is expected. Don't test it unless you're on an installed system.

## J. Install to a spare drive (only with a drive you're happy to wipe)

| # | Test | How | Pass when | Result |
|---|---|---|---|---|
| J1 | Right disk | Welcome → Launch installer → Partitions | The spare drive is selectable. **Read the name and size twice** before Erase disk | |
| J2 | Install | Erase disk, btrfs, fill in the user, Install | "All done" with no error | |
| J3 | Boot it | Remove the live USB, boot from the spare drive in the firmware menu | systemd-boot, then the ValkyrieOS login screen | |
| J4 | Sign in | Your password | Desktop appears. Connect to Wi-Fi, restart, sign in: it reconnects without asking again | |
| J5 | Repeat the basics | A3, B1, D2, D4, E2, F1, G3 on the installed system | Same results as live | |

## K. Saving logs (do this for any Fail)

In a terminal on the live system, with the log stick plugged in:

```
lsblk -o NAME,SIZE,LABEL,TRAN          # find the log stick's partition, e.g. sdc1 (not the ValkyrieOS stick)
udisksctl mount -b /dev/sdc1           # prints "Mounted /dev/sdc1 at /run/media/liveuser/..."
cd /run/media/liveuser/*/              # the folder it printed
lspci -k > hw-lspci.txt; lsusb > hw-lsusb.txt
journalctl -b > hw-journal.txt
cp /tmp/odin-wm.log hw-odin.txt
sync; cd; udisksctl unmount -b /dev/sdc1
```

If mounting fails, photograph the screen instead: files saved in the live system's home folder are
lost at shutdown.

## Results summary

| Section | Pass | Fail | Skip |
|---|---|---|---|
| A Boot | | | |
| B Graphics | | | |
| C Second screen | | | |
| D Input | | | |
| E Network | | | |
| F Sound and camera | | | |
| G Power | | | |
| H Desktop features | | | |
| J Install | | | |
