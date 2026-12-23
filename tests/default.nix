# The checks that run in virtual machines. `install` runs the real installer on
# an empty disk. The scenarios each boot their own copy of that disk, so they can
# run side by side, and changing one does not mean installing again.
{ pkgs, module, installer }:
let
  inherit (pkgs) lib;

  common = {
    virtualisation.diskImage = "./shared.qcow2";
    virtualisation.diskSize = 6 * 1024;
    virtualisation.memorySize = 1024;
    virtualisation.cores = 3;
    virtualisation.useEFIBoot = true;
    # Nothing here needs a network, and waiting for one takes half the boot.
    networking.dhcpcd.enable = false;
  };

  setup = { nodes, ... }: {
    imports = [ common ];
    # Runs from a second disk, so the first is free.
    virtualisation.emptyDiskImages = [ 1024 ];
    virtualisation.rootDevice = "/dev/vdb";
    virtualisation.fileSystems."/".autoFormat = true;
    nix.enable = true;
    nix.settings.substituters = lib.mkForce [ ];
    environment.systemPackages = [ installer ];
    system.extraDependencies = [ nodes.machine.system.build.toplevel ];
  };

  installed = device: {
    imports = [ common module ];
    virtualisation.useBootLoader = true;
    virtualisation.useDefaultFilesystems = false;
    virtualisation.efi.keepVariables = false;
    virtualisation.bootPartition = "/dev/disk/by-label/EBB-BOOT";
    virtualisation.fileSystems = import ../nix/filesystems.nix device;
    boot.loader.systemd-boot.enable = true;
    boot.loader.timeout = 0;
    system.switch.enable = true;
    ebb.enable = true;
    ebb.device = device;
  };

  plain = {
    imports = [ (installed "/dev/disk/by-label/ebb") ];
    ebb.keep = [ "/etc/late.conf" ];
    users.mutableUsers = false;
    users.users.ada = {
      isNormalUser = true;
      hashedPasswordFile = "/keep/.ebb/passwords/ada";
    };
    services.openssh.enable = true;
    # Two services whose state must be found without being told.
    systemd.services = lib.genAttrs [ "plain" "dynamic" ] (name: {
      wantedBy = [ "multi-user.target" ];
      serviceConfig = {
        Type = "oneshot";
        RemainAfterExit = true;
        StateDirectory = name;
        DynamicUser = name == "dynamic";
      };
      script = "echo boot >> /var/lib/${name}/boots";
    });
  };

  encrypted = {
    imports = [ (installed "/dev/mapper/ebb") ];
    # Stands in for typing the passphrase.
    boot.initrd.systemd.contents."/passphrase".text = "open sesame";
    boot.initrd.luks.devices = lib.mkForce {
      ebb = { device = "/dev/vda2"; keyFile = "/passphrase"; };
    };
  };

  check = name: nodes: prelude: pkgs.testers.runNixOSTest {
    name = "ebb-${name}";
    globalTimeout = 240;
    inherit nodes;
    testScript = { nodes, ... }: prelude nodes + builtins.readFile ./common.py + builtins.readFile ./${name}.py;
  };
  target = nodes: ''
    system = "${nodes.machine.system.build.toplevel}"
  '';

  install = check "install" { inherit setup; machine = plain; } target;
  scenario = name: check name { machine = plain; } (_: ''
    import shutil
    shutil.copyfile("${install}/disk.qcow2", machine.state_dir / "shared.qcow2")
  '');
in
{
  inherit install;
  keeping = scenario "keeping";
  history = scenario "history";
  dropping = scenario "dropping";
  encrypted = check "encrypted" { inherit setup; machine = encrypted; } target;
}
