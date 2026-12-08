# Template for Formula/mosh-rs.rb in github.com/Arunjay4213/homebrew-mosh-rs.
# scripts/update-tap-bucket.sh fills in the version and the archive hashes;
# the Release workflow runs it for each tag and pushes the result.
class MoshRs < Formula
  desc "Mobile shell (mosh) in Rust: wire-compatible with mosh 1.4, with real scrollback"
  homepage "https://github.com/Arunjay4213/mosh-rs"
  license "GPL-3.0-or-later"

  on_macos do
    on_arm do
      url "https://github.com/Arunjay4213/mosh-rs/releases/download/v@VERSION@/mosh-rs-v@VERSION@-aarch64-apple-darwin.tar.gz"
      sha256 "@SHA256:aarch64-apple-darwin@"
    end
    on_intel do
      url "https://github.com/Arunjay4213/mosh-rs/releases/download/v@VERSION@/mosh-rs-v@VERSION@-x86_64-apple-darwin.tar.gz"
      sha256 "@SHA256:x86_64-apple-darwin@"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/Arunjay4213/mosh-rs/releases/download/v@VERSION@/mosh-rs-v@VERSION@-aarch64-unknown-linux-musl.tar.gz"
      sha256 "@SHA256:aarch64-unknown-linux-musl@"
    end
    on_intel do
      url "https://github.com/Arunjay4213/mosh-rs/releases/download/v@VERSION@/mosh-rs-v@VERSION@-x86_64-unknown-linux-musl.tar.gz"
      sha256 "@SHA256:x86_64-unknown-linux-musl@"
    end
  end

  conflicts_with "mosh", because: "both install mosh, mosh-client and mosh-server"

  def install
    bin.install "mosh", "mosh-client", "mosh-server"
    man1.install "man/mosh.1", "man/mosh-client.1", "man/mosh-server.1"
    bash_completion.install "bash-completion/mosh"
  end

  test do
    assert_match "mosh-rs @VERSION@", shell_output("#{bin}/mosh --version")
    assert_match "mosh-rs @VERSION@", shell_output("#{bin}/mosh-client --version")
  end
end
