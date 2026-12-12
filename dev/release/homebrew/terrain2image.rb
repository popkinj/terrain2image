class Terrain2image < Formula
  desc "Render oblique, sun-lit, elevation-coloured views of a DEM, sea floor and all"
  homepage "https://github.com/popkinj/terrain2image"
  url "https://github.com/popkinj/terrain2image/archive/refs/tags/v0.1.0.tar.gz"
  # curl -sL https://github.com/popkinj/terrain2image/archive/refs/tags/v0.1.0.tar.gz | sha256sum
  sha256 "REPLACE_ME"
  license "MIT"
  head "https://github.com/popkinj/terrain2image.git", branch: "main"

  depends_on "rust" => :build

  def install
    system "cargo", "install", *std_cargo_args
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/terrain2image --version")
  end
end
