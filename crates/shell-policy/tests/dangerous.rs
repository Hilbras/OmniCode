//! Dangerous-command guard cases (old `dangerous-command-ask` test table).

use omnicode_shell_policy::{DangerousVerdict, analyze_command_line};

fn dangerous(command: &str) -> Option<String> {
    match analyze_command_line(command) {
        Some(DangerousVerdict::Dangerous(name)) => Some(name),
        _ => None,
    }
}

fn unanalyzable(command: &str) -> bool {
    analyze_command_line(command) == Some(DangerousVerdict::Unanalyzable)
}

#[test]
fn flags_simple_destructive_commands() {
    for (command, expected) in [
        ("shutdown -h now", "shutdown"),
        ("reboot", "reboot"),
        ("dd if=/dev/zero of=/dev/sda bs=1M", "dd"),
        ("/sbin/poweroff", "poweroff"),
        ("mkfs.ext4 /dev/sda1", "mkfs.ext4"),
        ("wipefs -a /dev/sda", "wipefs"),
        ("init 0", "init"),
        ("telinit 6", "telinit"),
        ("systemctl poweroff", "systemctl poweroff"),
        ("systemctl --user reboot", "systemctl reboot"),
        ("Restart-Computer -Force", "restart-computer"),
        ("Stop-Computer", "stop-computer"),
        ("bcdedit /set x y", "bcdedit"),
        ("diskpart /s script.txt", "diskpart"),
        ("format C:", "format"),
        ("SHUTDOWN /s /t 0", "shutdown"),
        ("shut\\down -h now", "shutdown"),
    ] {
        assert_eq!(
            dangerous(command).as_deref(),
            Some(expected),
            "command: {command}"
        );
    }
}

#[test]
fn unwraps_privilege_and_launch_wrappers() {
    for (command, expected) in [
        ("sudo reboot", "reboot"),
        ("sudo -u root reboot", "reboot"),
        ("sudo -u root rm --recursive --force dir", "rm -rf"),
        ("env rm -rf dir", "rm -rf"),
        ("env FOO=bar rm -rf dir", "rm -rf"),
        ("env -i FOO=bar shutdown now", "shutdown"),
        ("nohup rm -rf dir", "rm -rf"),
        ("exec reboot", "reboot"),
        ("command reboot", "reboot"),
        ("builtin shutdown now", "shutdown"),
        ("nice -n 5 poweroff", "poweroff"),
        ("nice --adjustment=5 shutdown now", "shutdown"),
        ("busybox poweroff", "poweroff"),
        ("busybox rm -rf dir", "rm -rf"),
        ("echo ok && shutdown now", "shutdown"),
        ("if halt; then echo x; fi", "halt"),
        ("echo $(reboot)", "reboot"),
    ] {
        assert_eq!(
            dangerous(command).as_deref(),
            Some(expected),
            "command: {command}"
        );
    }
}

#[test]
fn unwraps_nested_shells_and_eval() {
    for (command, expected) in [
        ("bash -c \"shutdown now\"", "shutdown"),
        ("bash -lc \"shutdown now\"", "shutdown"),
        ("bash -c \"env rm -rf dir\"", "rm -rf"),
        ("bash -c 'eval \"shutdown now\"'", "shutdown"),
        ("eval \"shutdown now\"", "shutdown"),
        ("eval rm -rf dir", "rm -rf"),
    ] {
        assert_eq!(
            dangerous(command).as_deref(),
            Some(expected),
            "command: {command}"
        );
    }
}

#[test]
fn rm_rf_variants_are_dangerous_except_temp() {
    for command in [
        "rm -rf /tmp/build /root",
        "rm -fr dir",
        "rm -r -f dir",
        "rm -R --force dir",
        "rm -rfv dir",
        "echo ok && rm -rf dir",
    ] {
        assert_eq!(
            dangerous(command).as_deref(),
            Some("rm -rf"),
            "command: {command}"
        );
    }
    for command in [
        "rm -rf /tmp/build",
        "rm -rf /temp/cache",
        "rm -rf /tmp",
        "rm -r dir",
        "rm -f dir",
    ] {
        assert_eq!(dangerous(command), None, "safe command: {command}");
    }
}

#[test]
fn benign_commands_are_not_flagged() {
    for command in [
        "ls -la",
        "git status",
        "printf hi",
        "echo ok && ls",
        "cargo test --all",
        "gh --body \"$(cat <<'EOF'\nit's\nEOF\n)\"",
    ] {
        assert_eq!(analyze_command_line(command), None, "command: {command}");
    }
}

#[test]
fn unanalyzable_commands_are_flagged() {
    for command in [
        "$CMD --force",
        "bash -c \"echo $HOME\"",
        "env $FLAGS",
        "echo \"unbalanced",
    ] {
        assert!(unanalyzable(command), "expected unanalyzable: {command}");
    }
}
