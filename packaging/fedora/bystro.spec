Name:           bystro
Version:        2.0.0
Release:        1%{?dist}
Summary:        Bystro High-Performance Linux Parallel Download Accelerator

License:        MIT
URL:            https://github.com/prestron/bystro
Source0:        bystro-%{version}.tar.gz

BuildRequires:  cargo, rust, gcc, openssl-devel, sqlite-devel, webkit2gtk4.1-devel
Requires:       openssl, sqlite, webkit2gtk4.1

%description
Bystro is a native multi-threaded download accelerator for Linux desktops.
It features Tokio TCP async connection pooling, HTTP range byte slicing,
and local loopback JSON-RPC daemon for Chrome & Firefox extensions.

%prep
%autosetup

%build
cargo build --release --manifest-path src-tauri/Cargo.toml

%install
rm -rf $RPM_BUILD_ROOT
mkdir -p %{buildroot}%{_bindir}
install -m 755 src-tauri/target/release/bystro-desktop %{buildroot}%{_bindir}/bystro

%files
%{_bindir}/bystro

%changelog
* Tue Jul 28 2026 Prestron Systems <dev@prestron.org> - 2.0.0-1
- Initial Fedora/RHEL release with Rust Tokio core engine and SQLite database.
