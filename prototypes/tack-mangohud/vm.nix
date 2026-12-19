let
  lock = builtins.fromJSON (builtins.readFile ../../flake.lock);
  system = "x86_64-linux";
  pkgs = import (builtins.fetchTree lock.nodes.nixpkgs.locked) {
    inherit system;
    config = { };
    overlays = [ ];
  };
  hud = import ./default.nix { inherit system; };
  python = pkgs.python3.withPackages (ps: [ ps.pillow ]);
  session = pkgs.writeShellScript "render-session" ''
    # Keep a virtual keyboard on the headless seat for MangoHud 0.8.4.
    ${pkgs.wtype}/bin/wtype -s 200000 &
    keyboard=$!
    ${python}/bin/python ${./render.py} sway
    echo $? > /tmp/render-status
    kill "$keyboard"
    swaymsg exit
  '';
  config = pkgs.writeText "sway.conf" ''
    output * mode 640x480
    default_border none
    xwayland force
    exec ${session}
  '';
in
pkgs.testers.runNixOSTest {
  name = "tack-mangohud-render";
  nodes.machine = {
    virtualisation = {
      cores = 2;
      memorySize = 2048;
    };
    users.users.tester.isNormalUser = true;
    hardware.graphics.enable = true;
    environment.systemPackages = [
      hud
      pkgs.xvfb
      pkgs.sway-unwrapped
      pkgs.xwayland
      pkgs.grim
      pkgs.scrot
      pkgs.mesa-demos
      pkgs.vulkan-tools
    ];
  };

  testScript = ''
    machine.wait_for_unit("multi-user.target")
    machine.succeed("Xvfb :99 -screen 0 800x600x24 -nolisten tcp >/tmp/xvfb.log 2>&1 &")
    machine.wait_until_succeeds("DISPLAY=:99 glxinfo -B | grep -i llvmpipe", timeout=30)
    mesa = (
        "LIBGL_ALWAYS_SOFTWARE=1 "
        "VK_DRIVER_FILES=/run/opengl-driver/share/vulkan/icd.d/lvp_icd.x86_64.json "
    )
    print(machine.succeed(f"DISPLAY=:99 {mesa} ${python}/bin/python ${./render.py} x11"))
    machine.succeed("install -d -m700 -o tester /run/render")
    print(machine.succeed(
        f"runuser -u tester -- env {mesa} XDG_RUNTIME_DIR=/run/render "
        "WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 "
        "timeout 180 sway -c ${config} 2>&1"
    ))
    machine.succeed("grep -qx 0 /tmp/render-status")
    for prefix in ("", "wayland-", "xwayland-"):
        for api in ("vulkan", "opengl"):
            for mode in ("off", "on"):
                machine.copy_from_machine(f"/tmp/{prefix}{api}-{mode}.png")
  '';
}
