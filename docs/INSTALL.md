# Installing Bystro

Status: the `.rpm`, `.deb` and AppImage come from `npm run tauri build`. The Flatpak in
`packaging/flatpak/` builds and starts locally (see [packaging/flatpak/README.md](../packaging/flatpak/README.md))
but is not on Flathub yet.

Bystro needs WebKitGTK 4.1 and GTK 3. The browser extension is installed separately (Firefox only,
see the README).

## Fedora (KDE Plasma or any spin)

```sh
sudo dnf install ./bystro-*.rpm
```

Take the file from the project's releases, or build it yourself:
`npm run tauri build -- --bundles rpm`, then look in `src-tauri/target/release/bundle/rpm/`.
dnf pulls in `webkit2gtk4.1` and `gtk3` automatically.

Optional helper tools (without them only the matching download types fail, with a message saying
what to install):

```sh
sudo dnf install yt-dlp megatools        # video pages, Mega links
sudo dnf install ffmpeg                  # joining HLS/DASH streams; see below
```

`ffmpeg` (the full one) is not in Fedora's own repositories because of codec patents. Enable
[RPM Fusion](https://rpmfusion.org/Configuration) free first, then
`sudo dnf install ffmpeg` (swap `ffmpeg-free` with `sudo dnf swap ffmpeg-free ffmpeg --allowerasing`
if it is already installed). Fedora's `ffmpeg-free` may be enough for stream joining but this has
not been checked.

### KDE specifics

- Bystro has no tray icon and sends no desktop notifications; it is a normal window.
- The package installs a desktop entry that claims `magnet:` links and `.torrent` files. To make
  Bystro the default for them in Plasma: System Settings -> Applications -> Default Applications
  (or File Associations for `application/x-bittorrent`), or from a terminal:

  ```sh
  xdg-mime default Bystro.desktop x-scheme-handler/magnet
  xdg-mime default Bystro.desktop application/x-bittorrent
  xdg-mime query default x-scheme-handler/magnet     # should print Bystro.desktop
  ```

- The desktop entry also claims the `bystro://` scheme. The browser extension uses it to start
  Bystro by itself when a download needs it and the app is not running. Firefox asks once whether
  to open Bystro; tick "always allow" so it does not ask again.

  The desktop file name depends on the package (`Bystro.desktop` for the Tauri rpm/deb; the
  Flatpak uses `io.github.jswithpreston.Bystro.desktop`). Check with
  `ls /usr/share/applications | grep -i bystro`.
- If the menu entry or associations do not show up right after installing, refresh the cache with
  `kbuildsycoca6 --noincremental` (Plasma 6) and log out and in if needed.

## Flatpak (Flathub, COSMIC Store, Discover)

Once the app is published on Flathub (not yet):

```sh
flatpak remote-add --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo
flatpak install flathub io.github.jswithpreston.Bystro
flatpak run io.github.jswithpreston.Bystro
```

The Flatpak bundles yt-dlp, ffmpeg and megatools and can write only to your Downloads folder
(other folders via the file chooser). The Firefox extension still reaches it on
`127.0.0.1:18442`; see packaging/flatpak/README.md for why, and note that this was not tested yet.
To build and install it locally, see the same README.

## Debian / Ubuntu

```sh
sudo apt install ./bystro_*_amd64.deb
sudo apt install ffmpeg megatools         # optional; yt-dlp via pipx install yt-dlp
```

## AppImage

```sh
chmod +x Bystro_*.AppImage && ./Bystro_*.AppImage
```

It does not register the magnet handler by itself. Install WebKitGTK 4.1 from your distribution
if it fails to start (on Fedora `sudo dnf install webkit2gtk4.1`).

## Uninstall

- Fedora: `sudo dnf remove bystro`. Debian/Ubuntu: `sudo apt remove bystro`.
- Flatpak: `flatpak uninstall --delete-data io.github.jswithpreston.Bystro`.
- AppImage: delete the file.
- Your data (download history, pairing key) stays in `~/.local/share/io.github.jswithpreston.Bystro/`
  (Flatpak: `~/.var/app/io.github.jswithpreston.Bystro/`). Delete it for a clean slate.
