# StrataOS Stateless Ephemeral Root & Reboot Persistence NixOS VM Test Specification.
{ pkgs, strataModule }:

pkgs.testers.runNixOSTest {
  name = "strata-vm-stateless-persistence";

  nodes.machine = { lib, ... }: {
    imports = [ strataModule ];

    strata = {
      hostname = "strata-vm";
      username = "alice";
      profile = "server";
      storage.disk = "/dev/vda";
      persistence = {
        preset = "minimal";
        directories = [ "/var/lib/strata-test" ];
        user.directories = [ "PersistedWork" ];
      };
    };

    virtualisation = {
      memorySize = 2048;
      cores = 2;
      # Ephemeral tmpfs root with dedicated Btrfs /persist subvolume drive
      emptyDiskImages = [ 2048 ];
      fileSystems = {
        "/" = lib.mkForce {
          device = "none";
          fsType = "tmpfs";
          options = [ "defaults" "size=1G" "mode=755" ];
          neededForBoot = true;
        };
        "/persist" = {
          device = "/dev/vdb";
          fsType = "btrfs";
          autoFormat = true;
          neededForBoot = true;
        };
      };
    };
    boot.initrd.supportedFilesystems = [ "btrfs" ];
  };

  testScript = ''
    start_all()
    machine.wait_for_unit("multi-user.target")

    # 1. Verify / is mounted as tmpfs, /persist is mounted as btrfs, and no units failed
    machine.succeed("findmnt -n -o FSTYPE / | grep -q '^tmpfs$'")
    machine.succeed("findmnt -n -o FSTYPE /persist | grep -q '^btrfs$'")
    machine.succeed("test -z \"$(systemctl --failed --no-legend)\"")
    mid_before = machine.succeed("cat /etc/machine-id").strip()
    assert len(mid_before) == 32, f"unexpected machine-id: {mid_before}"

    # 2. Write both ephemeral and persistent files before reboot
    machine.succeed("echo 'ephemeral-root-file' > /root-transient.txt")
    machine.succeed("mkdir -p /var/lib/strata-test && echo 'survived' > /var/lib/strata-test/state.txt")
    machine.succeed("mkdir -p /home/alice/PersistedWork && echo 'user-data' > /home/alice/PersistedWork/note.txt && chown -R alice:users /home/alice/PersistedWork")
    machine.succeed("mkdir -p /home/alice/.config/strata-app && echo 'key=value' > /home/alice/.config/strata-app/settings.conf && chown -R alice:users /home/alice/.config")

    # 3. Reboot VM and verify ephemeral root is wiped while /persist state survives
    machine.shutdown()
    machine.start()
    machine.wait_for_unit("multi-user.target")

    # 4. Verify root is wiped clean, no units failed, and machine-id persisted
    machine.fail("test -e /root-transient.txt")
    machine.succeed("test -z \"$(systemctl --failed --no-legend)\"")
    mid_after = machine.succeed("cat /etc/machine-id").strip()
    assert mid_before == mid_after, f"machine-id changed across reboot: {mid_before} != {mid_after}"

    # 5. Verify persistent system state survived
    machine.succeed("grep -q '^survived$' /var/lib/strata-test/state.txt")

    # 6. Verify persistent user state survived with correct ownership
    machine.succeed("grep -q '^user-data$' /home/alice/PersistedWork/note.txt")
    machine.succeed("grep -q '^key=value$' /home/alice/.config/strata-app/settings.conf")
    machine.succeed("stat -c '%U:%G' /home/alice/PersistedWork | grep -q '^alice:users$'")

    # 7. Verify zero-GUI strata-priv-helper (headless server profile omits strata-desktop) and exported NixOS metadata
    machine.succeed("test -x /run/current-system/sw/bin/strata-priv-helper")
    machine.fail("test -e /run/current-system/sw/bin/strata-desktop")
    machine.succeed("test -s /etc/strata/activated-manifest.json")
    machine.succeed("test -s /etc/strata/contract.json")
    machine.succeed("test -s /etc/strata/persistence.json")

    # 8. Verify automated Btrfs recovery snapshot service (using btrfs filesystem usage -b) creates a read-only snapshot
    machine.succeed("systemctl start strata-persist-snapshot.service")
    machine.succeed("ls -d /persist/.snapshots/auto-* | grep -q '/persist/.snapshots/auto-'")
    machine.succeed("test -z \"$(systemctl --failed --no-legend)\"")

    # 9. Verify Boot Health Guard attestation survived reboot & filtered Btrfs balance runs cleanly
    machine.succeed("${pkgs.jq}/bin/jq -e '.ok == true and .rootFs == \"tmpfs\" and .persistFs == \"btrfs\" and .persistOk == true and (.failedUnits | length == 0)' /run/strata/boot-health.json")
    machine.succeed("test \"$(wc -l < /var/log/strata-boot-health.jsonl)\" -ge 2")
    machine.succeed("systemctl start strata-btrfs-balance.service")
    machine.succeed("test -z \"$(systemctl --failed --no-legend)\"")

    # 10. Verify Round 2 Autonomous Intelligence engine (`strata-watch`), snapshot/ring-buffer, & circuit-breaker heal hook
    machine.succeed("test -x /run/current-system/sw/bin/strata-watch")
    machine.succeed("strata-watch self-test")
    machine.succeed("systemctl start strata-watch.service")
    machine.succeed("${pkgs.jq}/bin/jq -e '.healthScore >= 80 and .security.baselineTrackedFiles >= 1' /run/strata/health-snapshot.json")
    machine.succeed("test -s /var/log/strata-telemetry.jsonl")
    machine.succeed("strata-watch heal-unit --unit strata-persist-snapshot.service --dry-run")
    machine.succeed("test -s /var/log/strata-events.jsonl")
    machine.succeed("test -z \"$(systemctl --failed --no-legend)\"")

    # 11. Verify Round 3 Autonomous Cgroup v2 Orchestration, Zero-Trust Runtime Audit, Maintenance Gate & Decision Queue
    machine.succeed("systemctl show -p Slice strata-btrfs-balance.service | grep -q 'Slice=strata-background.slice'")
    machine.succeed("systemctl show -p Slice strata-persist-snapshot.service | grep -q 'Slice=strata-background.slice'")
    machine.succeed("systemctl show -p CPUWeight strata-background.slice | grep -q 'CPUWeight=25'")
    rc, gate_out = machine.execute("strata-watch maintenance-gate --json")
    assert rc in (0, 75), f"unexpected maintenance-gate exit code: {rc} ({gate_out})"
    import json as _json
    gate_doc = _json.loads(gate_out)
    assert isinstance(gate_doc.get("allowed"), bool) and isinstance(gate_doc.get("reasons"), list)
    machine.succeed("${pkgs.jq}/bin/jq -e '.scannedProcesses >= 5 and .securityPostureScore >= 50 and (.dnsPrivacy.score >= 25)' /run/strata/runtime-audit.json")
    machine.succeed("test -f /run/strata/decision-queue.json")
    # Safe failure-injection & decision-override roundtrip against isolated temp state dir (zero system pollution)
    machine.succeed("mkdir -p /tmp/r3-inject/run /tmp/r3-inject/log && printf '{\"ok\":false}\n{\"ok\":false}\n' > /tmp/r3-inject/log/strata-boot-health.jsonl")
    machine.succeed("printf '{\"units\":{\"chronyd.service\":{\"unit\":\"chronyd.service\",\"attemptEpochs\":[1,2,3],\"lastAttemptEpoch\":3,\"quarantined\":true,\"lastOutcome\":\"quarantined\"}}}\n' > /tmp/r3-inject/run/self-heal-state.json")
    machine.succeed("strata-watch tick --dry-run --state-dir /tmp/r3-inject/run --log-dir /tmp/r3-inject/log")
    machine.succeed("${pkgs.jq}/bin/jq -e '.proposals | any(.id == \"rollback-degraded-generation\" and .requiresHumanApproval == true and .status == \"pending\")' /tmp/r3-inject/run/decision-queue.json")
    machine.succeed("strata-watch decide --id rollback-degraded-generation --action defer --state-dir /tmp/r3-inject/run --log-dir /tmp/r3-inject/log")
    machine.succeed("${pkgs.jq}/bin/jq -e '.proposals | any(.id == \"rollback-degraded-generation\" and .status == \"deferred\")' /tmp/r3-inject/run/decision-queue.json")
    # Re-running tick must preserve human deferred decision without re-spamming
    machine.succeed("strata-watch tick --dry-run --state-dir /tmp/r3-inject/run --log-dir /tmp/r3-inject/log")
    machine.succeed("${pkgs.jq}/bin/jq -e '.proposals | any(.id == \"rollback-degraded-generation\" and .status == \"deferred\")' /tmp/r3-inject/run/decision-queue.json")
    machine.succeed("rm -rf /tmp/r3-inject")
    machine.succeed("test -z \"$(systemctl --failed --no-legend)\"")

    # 12. Verify Round 4 Predictive Resilience, Post-Activation Verification, Config Drift & Incident Correlation
    machine.succeed("systemctl is-active strata-post-activation-verify.service || systemctl start strata-post-activation-verify.service")
    machine.succeed("${pkgs.jq}/bin/jq -e '.passed == true and .rollbackRecommended == false' /run/strata/activation-verify.json")
    machine.succeed("systemctl start strata-watch.service")
    machine.succeed("strata-watch resilience --json | ${pkgs.jq}/bin/jq -e '.hardwareReliability.reliabilityScore >= 80 and .disasterRecovery.verifiedSnapshots >= 1 and .disasterRecovery.rpoMet == true and .configDrift.unexpectedCount == 0'")
    machine.succeed("test -s /var/log/strata-hardware-trends.jsonl")
    # Safe Round 4 failure-injection: verify-activation against missing persist root must fail cleanly & emit human-approved rollback proposal
    machine.succeed("mkdir -p /tmp/r4-inject/run /tmp/r4-inject/log")
    machine.fail("strata-watch verify-activation --strict --persist-root /tmp/r4-inject/nonexistent-persist --state-dir /tmp/r4-inject/run --log-dir /tmp/r4-inject/log")
    machine.succeed("${pkgs.jq}/bin/jq -e '.passed == false and .rollbackRecommended == true' /tmp/r4-inject/run/activation-verify.json")
    machine.succeed("${pkgs.jq}/bin/jq -e '.proposals | any(.id == \"rollback-failed-activation\" and .requiresHumanApproval == true and .status == \"pending\")' /tmp/r4-inject/run/decision-queue.json")
    machine.succeed("rm -rf /tmp/r4-inject")
    machine.succeed("test -z \"$(systemctl --failed --no-legend)\"")
  '';
}
