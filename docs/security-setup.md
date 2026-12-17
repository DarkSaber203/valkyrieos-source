# Disk encryption, Secure Boot and TPM unlocking

What ValkyrieOS does to protect a computer from the installer on, how it was tested, and what is still unproven.

## How it works

**Three choices in the installer** (`installer/`, a Calamares page): no encryption, LUKS2 with a passphrase (the
default), or LUKS2 that the TPM opens by itself. Both encrypted choices use Argon2id with cryptsetup's own benchmark
(in the test VM: 1 GiB of memory, 4 threads) and get a generated 256-bit recovery key. The installer shows the key, and
goes on only after two of its eight groups were typed back. The key is added to the disk beside the passphrase and both
are checked to open it, or the installation stops.

**One signed boot chain**, the same whether Secure Boot is off or on:
firmware → shim (signed by Microsoft) → systemd-boot (signed by this computer's key) → one signed image with the kernel,
initramfs and command line (`/boot/EFI/Linux/valkyrieos-KERNEL.efi`).

**The order is fixed:** encrypt while installing → this computer trusts the key → Secure Boot on → TPM key last. Each
step that needs a person is only prepared and explained, never skipped.

- *Route A, shim + MOK* (normal case): the user picks a one-time password, and shim's blue screen asks for it at the next
  restart. Then the user turns Secure Boot on in the firmware settings.
- *Route B, Setup Mode:* the Security window puts this computer's keys in the firmware, with Microsoft's.

**The Security window** (`valkyrie-security`) works out the next step from what the computer is really like at that moment
(`bootsec::next_step`), so closing it, restarting or failing halfway never leaves it in a wrong place. It opens by itself
after an installation, keeps quiet for a week after "Remind me later", and is always in Settings → Lock & Privacy.
`valkyrie-boot` does the work as root, through polkit.

**Updates:** pacman and mkinitcpio hooks build, sign and check a new image, and only then replace the old one, which stays
as `…-previous.efi` with its modules. If anything fails, the working image is kept.

**TPM:** bound to PCR 7 (Secure Boot state) and to PCR 15 being empty. The reasons, and why 0, 2, 4, 8, 9 and 11 are not
used, are in `valkyrie-core/src/bin/valkyrie-boot.rs` at `TPM_PCRS`.

**Systems installed earlier** are left alone: the update only writes a status file. "Secure Boot" in Welcome, or Settings,
offers to set them up.

## Where this differs from the request

- **Two signed files, not one:** systemd-boot and the kernel image. With systemd-boot there is a menu, the previous kernel
  and Windows can be picked, and both files are signed together.
- **Microsoft's certificates always go in** on Route B, not only next to Windows. Graphics cards and shim need them too.
- **PCR 15 was added.** With PCR 7 alone, somebody could swap in a prepared disk and have the TPM hand over the key.
- **The live ISO is not signed**, so at install time Secure Boot is off or in Setup Mode.

## Test report (2026-12-17)

Where: QEMU/KVM with OVMF (Secure Boot firmware) and swtpm. The installer was the 2026.12.16 ISO with this work's
installer page, settings and packages (`valkyrie-shell` 0.7.0-88 to 92, `valkyrie-themes` 0.7.0-9) put on top. **No ISO
with all of it built in has been made yet.**

| Asked for | Result |
|---|---|
| Secure Boot on, off, Setup Mode | Pass: boots in all three; keys from both routes |
| TPM: bind, restart, unlock by itself | Pass |
| Change PCR 7 (Secure Boot off) | Pass: asks for the passphrase; unlocks by itself again when turned back on |
| Kernel update after enrollment | Pass: 7.3.8 → 7.3.9 under Secure Boot with the TPM; `-previous` boots too |
| Windows next to it | **Not tested with Windows.** With a stand-in disk: detected, warned about, its boot entry kept. Route B leaves both certificates Windows starts with (PCA 2011 and UEFI CA 2023) in the firmware |
| Another TPM, or none | Pass: the recovery key and the passphrase open the disk; the window offers to set unlocking up again, and it works |
| Installer: no encryption | Pass, with "Not now" for Secure Boot |
| Installer: passphrase | Pass, in Setup Mode on a machine without a TPM |
| Installer: automatic unlocking | Pass, from the blue screen to a start with nothing typed |
| Leaving the wizard halfway | Pass where tried: blue screen missed, refused password, wrong passphrase, "Remind me later" at Secure Boot. "Remind me later" at the other steps is only covered by unit tests |
| Old installation, update only | Pass: same boot files and entries, boots, no window. Then set up by hand through the window, with a new recovery key |
| Breaking the image build on purpose (no signer, missing hooks, damaged image) | Pass: the working image stays |
| Secure Boot on without the key confirmed | Refused by shim, as it should be. Turning it off, or "Enroll key from disk", recovers |
| Passphrase, recovery key or one-time password in a log | None found |

**Found by testing and fixed:** after a TPM was replaced, setting it up again did nothing, because `systemd-cryptenroll`
took the old key for the new one; a failed unlocking test was forgotten when the window was closed; on installations
without a TPM the passphrase prompt was plain text when the firmware uses a serial port.

**Not tried:** real hardware, real Windows, manual partitioning with encryption, more than one encrypted partition,
fingerprint or keyboard layouts other than US at the disk prompt, Orca in these windows, a finished ISO.

## Where real computers may differ

- **Setup Mode** has a different name and place in every firmware ("Clear Secure Boot keys", "Custom mode", "Delete PK").
  Some put the factory keys back at the next restart, and then Route A is the way.
- **Microsoft's third-party certificate** is switched off on many newer laptops ("Secured-core"). shim cannot start until
  it is allowed. The window warns when the certificate is missing.
- **PCR 7** also changes with updates to the list of revoked certificates (dbx), through fwupd or Windows. That costs one
  passphrase, and then setting unlocking up again. Some firmware measures more into PCR 7 than it should.
- **The blue screen** is shown in the firmware's own graphics mode, with the firmware's keyboard driver. Bluetooth keyboards
  do not work there. The layout is US, which is why the one-time password has only small letters and digits.
- **Firmware TPMs** (fTPM, PTT) are often cleared by a firmware update or a BIOS reset. The recovery key and passphrase
  are not affected.
- **Some firmware forgets boot entries.** A copy of the chain is kept at `EFI/BOOT/BOOTX64.EFI`.

## Good to know

- The recovery key needs its dashes at the prompt.
- Three wrong passphrases give a text screen. Press Enter there to be asked again, or restart.
- Extra encrypted partitions made by hand get the recovery key, but the TPM opens only the system disk.
- The new texts are in English only so far.
