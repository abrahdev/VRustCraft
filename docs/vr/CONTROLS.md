# VRustCraft VR controls and settings (Quest 3 / Touch Plus)

Default gameplay bindings follow Vivecraft's Oculus Touch defaults:

- **Right trigger**: attack / mine (right hand aim ray).
- **A (right)**: use / place.
- **B (right)**: radial menu.
- **Left trigger**: teleport (Vivecraft's Move Forward fallback while teleport is disabled).
- **Left grip / right grip**: previous / next hotbar slot.
- **Left stick**: move (automatic sprint at full forward).
- **Right stick**: snap turn (45°; configurable).
- **Left stick click**: jump.
- **Right stick click**: sneak (toggle).
- **X (left)**: inventory.
- **Y (left)** or **Menu**: pause / in-game menu.
- **Oculus (right)**: back.
- **GUI laser**: right trigger = left click, A = right click, right grip = middle click,
  left grip = Shift, right stick = scroll.

The gameplay laser is drawn as a white, slightly translucent beam. Pointing it at the
left wrist HUD highlights the hovered hotbar slot and right trigger selects it.

## HUD and limbs

- Both player arms and the held items are drawn in world space at the tracked
  controller aim pose (floating forearms, free of the shoulders by default; world-depth
  tested). Held items sit at the palm in controller space: blocks and flat items at the
  hand, swords/tools angled forward, the bow upright along the aim ray.
- Standing gameplay shows the HUD (hotbar, health, hunger, XP) on the left forearm by
  default (Vivecraft `Wrist` lock mode). The strip is attached rigidly to the left forearm
  pose, so it rolls and turns with the arm instead of billboarding to the head; the laser
  still highlights and selects its slots. Menus and title screens are lowered 12 cm below
  eye level.
- Physical head movement follows free-Y roomscale: moving your head horizontally walks the
  body with collision and keeps the view anchored to it, while lowering your headset lowers
  the view naturally (hands, items, aim and shoulders follow) instead of making the world
  rise. Recenter/resume resets the height baseline.
- The boot/loading screen is drawn in the head-locked UI quad layer over a static black
  eye frame (same image to both eyes, a few calm status lines) so loading does not cause
  binocular strain.
- **Interface placement**: by default (`Forearm`) the title, pause, options and inventory
  panels are carried on the left forearm like a wrist screen. `Floating (fixed)` anchors a
  panel in front of you where the screen was opened (it stays put in the world as you move
  or turn your head; open a new screen to place it in front of you again); `Follows head`
  makes it track your head every frame. Change it under `Interface` in VR Settings.
- **Body**: `Body: Visible` (default) draws your own torso and legs in first-person VR
  (head and arms are left to the headset and tracked arms); `Hidden` turns it off.
- **Aiming**: arrows and thrown projectiles leave along the tracked controller aim (where
  the bow/arm points), not where the head looks; blocking, placing and mining use the same
  controller ray.
- The character body and shoulders turn with the view immediately; recentering (Quest
  button / pause-resume / reference-space snap) puts the view back on the character.
- Full-screen gray menu backdrops are skipped in VR so menus float over the world/title.
- Seated mode always uses the head-locked HUD.

## Inventory quick actions

Inventory, container and creative screens show three laser-clickable buttons under the
window in VR, acting on the slot the laser hovered last:

- **Pick Block**: creative clones a full stack of the hovered item onto the cursor; survival
  swaps a matching stack from your inventory into the selected hotbar slot.
- **Take Stack**: picks up the hovered stack onto the cursor (creative item tabs give a
  full stack).
- **Duplicate** (creative only): copies a full stack of the hovered item into the first
  empty player inventory/hotbar slot (or leaves it on the cursor when full).

## Adding files on the Quest (shader packs, resource packs, mods)

The no-dex VR APK keeps its game folder in app-private storage and has no Android document
picker, so it drains an **import inbox** in its own external files folder instead. That
folder is readable over USB / `adb` without any permission:

```
/sdcard/Android/data/dev.vrustcraft/files/import/
```

Copy `.zip` resource packs, `shaders/` shader-pack zips, `.hshader` packages, `.hmod` mods,
world saves (`.zip` with `level.dat`) or resource bundles into it. The running game checks
the inbox and installs them into `resourcepacks/`, `shaderpacks/`, `horizon-mods/`, `saves/`
or `resources/`, removing the queued file and showing the import banner; a file left there
is also installed at the next launch. From a PC:

```
packaging/vr/import_quest.sh shader.zip mod.hmod
# or directly:
adb push shader.zip /sdcard/Android/data/dev.vrustcraft/files/import/
```

Iris/OptiFine shader packs (`shaders/` format) run in stereo VR: each eye renders the world with
its own view and asymmetric projection, and the pack's post chain runs into that eye's swapchain
image. Eye resolution stays at the swapchain's native size (`1.00x`), so heavy shadow/composite
packs can cost significant frame time; try a Fast profile first on Quest. Horizon's own
`.hshader` packages remain disabled in VR for now. Resource packs and data/content mods use the
normal game paths.

## Settings

Horizon Settings (Options → Horizon Settings) has a **VR Settings** section that edits
`vr.json` live:

- Eye resolution (`0.75x`, `1.00x`, `1.25x`, `1.50x`; takes effect on next launch,
  default `1.00x` native per-eye resolution).
- Refresh rate (`72 Hz` / `90 Hz`; default `90 Hz`; takes effect on next launch).
- World scale (`0.5`–`2.0`).
- HUD: `Wrist` / `Head`.
- Mode: `Standing` / `Seated`.
- Interface: `Forearm` (default) / `Floating (fixed)` / `Follows head`.
- Body: `Visible` (default) / `Hidden`.
- Arms: `Forearm (free)` (default, follows only the controller) / `Anchored to shoulder`.
- Player height (`1.40`–`2.00 m`).
- Auto sprint and snap/smooth turn step.
- `vr.json` also keeps the existing `comfort`, `input`, and `locomotion` sections.
