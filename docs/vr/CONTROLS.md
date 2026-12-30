# VRustCraft VR controls and settings (Quest 3 / Touch Plus)

Default VR Touch Plus bindings (all remappable in VR Settings; see the table at the end):

- **Left trigger**: place / use.
- **Right trigger**: break / grab.
- **Left grab / right grab**: previous / next hotbar slot.
- **Left stick**: move (click to sprint; automatic sprint at full forward by default).
- **Right stick**: turn (click to crouch; snap turn 45° by default).
- **A (right)**: radial menu (hold to choose, release to commit).
- **B (right)**: jump.
- **X (left)**: inventory.
- **Y (left)**: teleport to the aimed block surface.
- **Menu**: pause / in-game menu.
- **Meta**: reserved for the system (never consumed).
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
- The boot/loading screen is drawn in the head-locked UI quad layer over the stereo
  title/environment panorama, so the environment is visible while resources and shader
  packs load.
- **Interface placement**: by default (`Follows head`) the title, pause, options and inventory
  panels float in front of you square-on and track the head every frame, with no pitch, roll
  or perspective skew. `Floating (fixed)` keeps an upright panel in the world where it was
  opened (turning only around the vertical axis to face you); `Forearm` carries the panel on
  the left forearm. Change it under `Interface` in VR Settings.
- **Body**: `Body: Hidden` (default) hides your torso and legs; `Visible` draws the body in
  first-person VR (head and arms are left to the headset and tracked arms).
- **Aiming**: arrows and thrown projectiles leave along the tracked controller aim (where
  the bow/arm points), not where the head looks; blocking, placing and mining use the same
  controller ray.
- The character body and shoulders turn with the view immediately; recentering (Quest
  button / pause-resume / reference-space snap) puts the view back on the character.
- Full-screen gray menu backdrops are skipped in VR so menus float over the world/title.
- Seated mode only raises/calibrates the camera height for comfortable play; it keeps physical
  roomscale movement and does not force the interface to a different placement mode.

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
image. The VR default turns on per-eye TAA; when a pack replaces the world post chain, the VR
FXAA fallback filters the pack's final picture. Eye resolution can be raised live to supersample,
though heavy shadow/composite packs cost significant frame time; try a Fast profile first on
Quest. Horizon's own `.hshader` packages remain disabled in VR for now. Resource packs and
data/content mods use the normal game paths.

## Settings

Horizon Settings (Options → Horizon Settings) has a **VR Settings** section that edits
`vr.json` live:

- Eye resolution (`0.75x`, `1.00x`, `1.25x`, `1.50x`; applies live by resizing the OpenXR
  swapchain, default `1.00x` native per-eye resolution).
- Refresh rate (`72`, `80`, `90`, `120`, `144`, `180`, `200`, `207 Hz`; default `90 Hz`;
  requested live; Horizon OS 2.7+ Quest 3 offers the extended rates; unsupported rates fall
  back to 90/72).
- World scale (`0.5`–`2.0`; re-anchors around the head live and actually scales the rendered
  world: larger values make blocks appear smaller).
- HUD: `Wrist` / `Head`.
- Mode: `Standing` / `Seated` (Seated keeps roomscale and only adjusts camera height).
- Interface: `Follows head` (default) / `Floating (fixed)` / `Forearm`.
- Body: `Hidden` (default) / `Visible`.
- Arms: `Forearm (free)` (default, follows only the controller) / `Anchored to shoulder`.
- Player height (`1.40`–`2.00 m`): the player's physical eye height; taller values lower the
  rendered camera (`1.62 - height`) and shorter values raise it so everyone sees at the same
  in-game eye level.
- Auto sprint and snap/smooth turn step.
- **VR Controls:** every stick, trigger, grip and face/menu button can be remapped live.
- `vr.json` also keeps the existing `comfort`, `input`, and `locomotion` sections.

## Live tuning file

`vr-tuning.json` sits beside the import inbox in the app's external files folder:

```
/sdcard/Android/data/dev.vrustcraft/files/vr-tuning.json
```

The VR loop re-reads it every 0.4 s and applies changes live (no rebuild):

```sh
adb pull /sdcard/Android/data/dev.vrustcraft/files/vr-tuning.json
# edit wrist_offset, wrist_rotation_deg, ui_offset_m, standing_eye_height,
# seated_eye_height, eye_offset_m, seated_eye_offset_m or world_scale_override
adb push vr-tuning.json /sdcard/Android/data/dev.vrustcraft/files/vr-tuning.json
```

Defaults are written on first launch; missing fields keep their defaults, values are clamped,
and invalid JSON keeps the previous values (logged as `VR tuning ...`).

## Default VR controller layout

| Control | Default action |
|---|---|
| Left Thumbstick | Move (press to sprint) |
| Right Thumbstick | Turn left/right (press to crouch) |
| Left Trigger | Place / use |
| Right Trigger | Break / grab |
| Left Grab | Scroll hotbar left |
| Right Grab | Scroll hotbar right |
| X | Inventory |
| Y | Teleport |
| A | Radial menu |
| B | Jump |
| Menu Button | Pause / Esc |
| Meta Button | Reserved for Meta Home (not consumed) |
