# mosh-rs for Fedora COPR (docs/PACKAGING.md). Builds from the release
# source with Fedora's own Rust, so the binaries link Fedora's glibc. cargo
# downloads the crates while building, so the COPR project needs "Enable
# internet access during builds". The release .rpm (packaging/nfpm.yaml)
# has the same name, files, Provides and Conflicts.
Name:           mosh-rs
Version:        0.1.5
Release:        1%{?dist}
Summary:        Mobile shell (mosh) in Rust, wire-compatible with mosh 1.4
License:        GPL-3.0-or-later
URL:            https://github.com/Arunjay4213/mosh-rs
Source0:        %{url}/archive/refs/tags/v%{version}/%{name}-%{version}.tar.gz

# The workspace's minimum supported Rust (rust-version in Cargo.toml).
BuildRequires:  cargo >= 1.89
BuildRequires:  rust >= 1.89
BuildRequires:  gcc
Recommends:     openssh-clients
# mosh-server writes utmp records through its helper (PLAN.md 9.2).
Recommends:     libutempter
# Both install /usr/bin/mosh, mosh-client, mosh-server, their man pages and
# the bash completion.
Provides:       mosh
Conflicts:      mosh

%description
mosh-rs is a Rust port of mosh, the mobile shell: a remote terminal that
stays connected across sleep and network changes and echoes keystrokes
locally on slow links. It is wire-compatible with mosh 1.4.0, so it works
with the mosh-server already installed on a host, and adds real scrollback
(mosh --scrollback) when both ends run mosh-rs.

%prep
%autosetup -n %{name}-%{version}

%build
# Fedora's RUSTFLAGS (set by %%build) add debug info; rpm moves it into
# a -debuginfo package and strips the binaries.
cargo build --release --locked -p mosh

%install
install -Dm0755 -t %{buildroot}%{_bindir} target/release/mosh target/release/mosh-client target/release/mosh-server
install -Dm0644 -t %{buildroot}%{_mandir}/man1 man/mosh.1 man/mosh-client.1 man/mosh-server.1
install -Dm0644 -t %{buildroot}%{bash_completions_dir} conf/bash-completion/completions/mosh

%check
%{buildroot}%{_bindir}/mosh --version | grep -q '^mosh-rs %{version} '

%files
%license LICENSE
%doc README.md
%{_bindir}/mosh
%{_bindir}/mosh-client
%{_bindir}/mosh-server
%{_mandir}/man1/mosh.1*
%{_mandir}/man1/mosh-client.1*
%{_mandir}/man1/mosh-server.1*
%{bash_completions_dir}/mosh

%changelog
* Tue Dec 08 2026 Arunjay Agrawal <79047171+Arunjay4213@users.noreply.github.com> - 0.1.5-1
- First COPR package
