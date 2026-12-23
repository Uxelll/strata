{ lib, rustPlatform }:
rustPlatform.buildRustPackage {
  pname = "ebb";
  version = (lib.importTOML ../Cargo.toml).package.version;
  src = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.unions [ ../src ../Cargo.toml ../Cargo.lock ];
  };
  cargoLock.lockFile = ../Cargo.lock;
  meta = {
    description = "Keeps what you chose, forgets the rest, and lets you change your mind";
    license = lib.licenses.mit;
    mainProgram = "ebb";
    platforms = lib.platforms.linux;
  };
}
