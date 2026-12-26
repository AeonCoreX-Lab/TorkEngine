use std::fmt;

/// A capability a mod may declare in its manifest and that a host
/// function may require. There is deliberately no filesystem, network,
/// process or environment permission: those can never be granted, and
/// asking for one is a hard manifest error (see [`Permission::parse`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Permission {
    Log,
    ReadWorld,
    ModifyWorld,
    SpawnEntity,
    Ui,
}

impl Permission {
    pub fn as_str(&self) -> &'static str {
        match self {
            Permission::Log => "log",
            Permission::ReadWorld => "read_world",
            Permission::ModifyWorld => "modify_world",
            Permission::SpawnEntity => "spawn_entity",
            Permission::Ui => "ui",
        }
    }

    pub fn all() -> [Permission; 5] {
        [
            Permission::Log,
            Permission::ReadWorld,
            Permission::ModifyWorld,
            Permission::SpawnEntity,
            Permission::Ui,
        ]
    }

    /// Names that are recognised as sandbox-escape attempts rather than
    /// typos, so the error can say "forbidden" instead of "unknown".
    pub fn is_forbidden_name(name: &str) -> bool {
        matches!(
            name,
            "filesystem"
                | "file"
                | "files"
                | "fs"
                | "network"
                | "net"
                | "socket"
                | "sockets"
                | "http"
                | "process"
                | "exec"
                | "shell"
                | "env"
                | "environment"
                | "ffi"
                | "native"
                | "syscall"
                | "threads"
                | "time"
                | "random"
        )
    }

    pub fn parse(name: &str) -> Option<Permission> {
        match name {
            "log" => Some(Permission::Log),
            "read_world" => Some(Permission::ReadWorld),
            "modify_world" => Some(Permission::ModifyWorld),
            "spawn_entity" => Some(Permission::SpawnEntity),
            "ui" => Some(Permission::Ui),
            _ => None,
        }
    }
}

impl fmt::Display for Permission {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}
