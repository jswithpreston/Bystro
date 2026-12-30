# Source RPM spec for COPR / local rpmbuild. Offline build: Cargo crates and npm packages come
# from two vendor tarballs you create before building (see the Source1/Source2 comments below).
# Only a source RPM was produced from it (with dummy sources); no binary build or COPR run yet.
%global app_id io.github.jswithpreston.Bystro

Name:           bystro
Version:        2.0.0
Release:        1%{?dist}
Summary:        Parallel download accelerator with a Firefox companion extension
License:        MIT
URL:            https://github.com/jswithpreston/Bystro
# git archive --prefix=Bystro-%%{version}/ -o bystro-%%{version}.tar.gz v%%{version}
Source0:        bystro-%{version}.tar.gz
# cd Bystro-%%{version}/src-tauri && cargo vendor --locked ../vendor > ../cargo-config.toml
# tar cJf bystro-%%{version}-cargo-vendor.tar.xz vendor cargo-config.toml
Source1:        bystro-%{version}-cargo-vendor.tar.xz
# npm ci --ignore-scripts && tar cJf bystro-%%{version}-node-modules.tar.xz node_modules
Source2:        bystro-%{version}-node-modules.tar.xz

ExclusiveArch:  x86_64 aarch64
BuildRequires:  cargo
BuildRequires:  rust
BuildRequires:  nodejs
BuildRequires:  npm
BuildRequires:  gcc
BuildRequires:  gcc-c++
BuildRequires:  make
BuildRequires:  pkgconfig(webkit2gtk-4.1)
BuildRequires:  pkgconfig(gtk+-3.0)
BuildRequires:  pkgconfig(openssl)
BuildRequires:  pkgconfig(librsvg-2.0)
BuildRequires:  desktop-file-utils
BuildRequires:  libappstream-glib
Requires:       webkit2gtk4.1
Requires:       gtk3
Recommends:     yt-dlp
Recommends:     ffmpeg
Suggests:       megatools

%description
Bystro splits each download into several byte-range segments and fetches them in
parallel, with pause, resume, a speed limit and a download history. It handles HTTP(S),
FTP, torrents and magnet links, and uses yt-dlp, ffmpeg and megatools (when installed)
for video pages, streams and Mega links. A companion Firefox extension sends browser
downloads to it over the loopback address.

%prep
%autosetup -n Bystro-%{version}
tar xf %{SOURCE1} -C src-tauri
tar xf %{SOURCE2}
mkdir -p src-tauri/.cargo
cp src-tauri/cargo-config.toml src-tauri/.cargo/config.toml

%build
export TAURI_CONFIG='{"identifier":"%{app_id}"}'
npm run build
npm run tauri build -- --no-bundle -- --locked --offline

%install
install -Dm755 src-tauri/target/release/bystro-desktop %{buildroot}%{_bindir}/bystro-desktop
install -Dm644 packaging/flatpak/%{app_id}.desktop %{buildroot}%{_datadir}/applications/%{app_id}.desktop
install -Dm644 packaging/flatpak/%{app_id}.metainfo.xml %{buildroot}%{_metainfodir}/%{app_id}.metainfo.xml
install -Dm644 packaging/flatpak/%{app_id}.svg %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/%{app_id}.svg
install -Dm644 packaging/flatpak/%{app_id}.png %{buildroot}%{_datadir}/icons/hicolor/512x512/apps/%{app_id}.png

%check
desktop-file-validate %{buildroot}%{_datadir}/applications/%{app_id}.desktop

%files
%license LICENSE
%doc README.md
%{_bindir}/bystro-desktop
%{_datadir}/applications/%{app_id}.desktop
%{_metainfodir}/%{app_id}.metainfo.xml
%{_datadir}/icons/hicolor/scalable/apps/%{app_id}.svg
%{_datadir}/icons/hicolor/512x512/apps/%{app_id}.png

%changelog
* Tue Dec 29 2026 jswithpreston <prestron@proton.me> - 2.0.0-1
- Initial spec
