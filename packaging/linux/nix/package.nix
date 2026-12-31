{
  lib,
  rustPlatform,
  stdenv,
  autoPatchelfHook,
  makeWrapper,
  pkg-config,
  cmake,
  protobuf,
  lld,
  alsa-lib,
  dbus,
  fontconfig,
  freetype,
  libGL,
  libpulseaudio,
  libx11,
  libxcb,
  libxkbcommon,
  vulkan-loader,
  wayland,
}:
let
  root = ../../..;
  manifest = lib.importTOML (root + "/Cargo.toml");
  appId = "io.github.RuchinAudichya.Velo";
  # Opened at run time rather than linked, so Nix cannot find them by itself.
  loaded = [
    libGL
    libpulseaudio
    libx11
    libxcb
    libxkbcommon
    vulkan-loader
    wayland
  ];
in
rustPlatform.buildRustPackage {
  pname = "velo";
  inherit (manifest.workspace.package) version;
  src = lib.cleanSource root;

  cargoLock = {
    lockFile = root + "/Cargo.lock";
    # The Git dependencies are pinned by revision in Cargo.lock already.
    allowBuiltinFetchGit = true;
  };

  nativeBuildInputs = [
    autoPatchelfHook
    makeWrapper
    pkg-config
    cmake
    protobuf
    lld
    rustPlatform.bindgenHook
  ];
  buildInputs = loaded ++ [
    stdenv.cc.cc.lib
    alsa-lib
    dbus
    fontconfig
    freetype
  ];
  dontUseCmakeConfigure = true;

  cargoBuildFlags = [
    "--bin=velo"
    "--bin=velod"
    "--bin=velo-cli"
  ];
  # Nixpkgs asks for the system's SQLite. Velo builds its own, with the options
  # in .cargo/config.toml.
  preBuild = ''
    export LIBSQLITE3_SYS_USE_PKG_CONFIG=0
  '';
  # The tests run in CI, against the same lock file.
  doCheck = false;

  postInstall = ''
    install -Dm644 packaging/linux/${appId}.png -t $out/share/icons/hicolor/256x256/apps
    install -Dm644 packaging/linux/${appId}.desktop -t $out/share/applications
    install -Dm644 packaging/linux/${appId}.metainfo.xml -t $out/share/metainfo
    install -Dm644 LICENSE THIRD-PARTY-NOTICES.txt -t $out/share/licenses/velo
  '';
  postFixup = ''
    for program in velo velod; do
      wrapProgram $out/bin/$program \
        --prefix LD_LIBRARY_PATH : ${lib.makeLibraryPath loaded}
    done
  '';

  meta = {
    description = "Fast, native WhatsApp client for the desktop";
    homepage = "https://github.com/Ruchin-Audichya/velo";
    license = lib.licenses.mit;
    mainProgram = "velo";
    platforms = [
      "x86_64-linux"
      "aarch64-linux"
    ];
  };
}
