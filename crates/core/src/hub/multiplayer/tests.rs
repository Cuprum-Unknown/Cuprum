use super::*;

#[test]
fn a_connected_host_reports_the_tunnel_port() {
    let state = Hub::polled_tunnel_state(Role::Host, 25566, 2);
    assert_eq!(
        state,
        TunnelState::Connected {
            virtual_ip: Ipv4Addr::new(10, 144, 144, 1),
            port: 25566,
            local_port: None,
        }
    );
}

#[test]
fn a_host_alone_is_still_waiting() {
    assert_eq!(
        Hub::polled_tunnel_state(Role::Host, 25565, 1),
        TunnelState::WaitingPeer
    );
}

#[test]
fn a_guest_without_a_forward_is_waiting() {
    assert_eq!(
        Hub::polled_tunnel_state(Role::Guest, 25565, 3),
        TunnelState::WaitingPeer
    );
}

#[cfg(unix)]
mod lifecycle {
    use std::fs;
    use std::net::TcpListener;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;

    use super::*;
    use crate::test_support::temp_dir;

    fn fake_script(directory: &Path, name: &str, contents: &str) {
        let path = directory.join(name);
        fs::write(&path, contents).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn fake_hub(directory: &Path, core: &str, cli: &str) -> Hub {
        fake_script(directory, "easytier-core", core);
        fake_script(directory, "easytier-cli", cli);
        let mut hub = Hub::open_at(directory.join("data"));
        hub.set_multiplayer_core_path(Some(directory.to_path_buf()))
            .unwrap();
        hub
    }

    #[test]
    fn one_peer_query_per_poll_and_terminal_failure_reaps_the_tunnel() {
        let directory = temp_dir("multiplayer-query");
        let mut hub = fake_hub(
            &directory,
            "#!/bin/sh\nexec sleep 30\n",
            r#"#!/bin/sh
root=${0%/*}
echo queried >> "$root/queries"
test ! -e "$root/fail" || exit 4
printf '%s\n' '[{"hostname":"guest","ipv4":"10.144.144.2","cost":"Local","nat_type":"Unknown"}]'
"#,
        );
        hub.join_room(&RoomCode::generate().encode(), 0).unwrap();
        let (state, peers) = hub.poll_tunnel();
        assert_eq!(state, TunnelState::WaitingPeer);
        assert_eq!(peers.len(), 1);
        assert_eq!(
            fs::read_to_string(directory.join("queries")).unwrap(),
            "queried\n"
        );

        fs::write(directory.join("fail"), "").unwrap();
        assert_eq!(hub.poll_tunnel().0, TunnelState::WaitingPeer);
        assert_eq!(hub.poll_tunnel().0, TunnelState::WaitingPeer);
        let (state, peers) = hub.poll_tunnel();
        assert!(matches!(&state, TunnelState::Failed(reason) if reason.contains("exit status: 4")));
        assert!(peers.is_empty());
        assert!(hub.tunnel.is_none());
        assert!(hub.room_code().is_none());
        assert_eq!(hub.poll_tunnel().0, state);
        hub.leave_multiplayer();
        assert_eq!(hub.poll_tunnel().0, TunnelState::Idle);
        drop(hub);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn host_port_restart_rolls_back_after_the_new_process_exits() {
        let directory = temp_dir("multiplayer-rollback");
        let mut hub = fake_hub(
            &directory,
            r#"#!/bin/sh
root=${0%/*}
for argument do
    case "$argument" in
        cuprum-host-*) hostname="$argument";;
    esac
done
if test -f "$root/reject" && test "$(cat "$root/reject")" = "$hostname"; then exit 23; fi
echo "$hostname" > "$root/hostname"
echo "$hostname" >> "$root/starts"
exec sleep 30
"#,
            r#"#!/bin/sh
hostname=$(cat "${0%/*}/hostname") || exit 1
printf '[{"hostname":"%s","ipv4":"10.144.144.1","cost":"Local","nat_type":"Unknown"}]\n' "$hostname"
"#,
        );
        let reserve = || TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let (old_socket, new_socket) = (reserve(), reserve());
        let old = old_socket.local_addr().unwrap().port();
        let new = new_socket.local_addr().unwrap().port();
        drop((old_socket, new_socket));
        let code = hub.start_host(old).unwrap();
        fs::write(directory.join("reject"), crate::room::host_hostname(new)).unwrap();
        assert!(matches!(
            hub.restart_host_port(new),
            Err(HubError::Tunnel(_))
        ));
        assert_eq!(hub.room_code(), Some(code));
        assert_eq!(hub.host_tunnel_port(), Some(old));
        assert_eq!(hub.poll_tunnel().0, TunnelState::WaitingPeer);
        let expected = crate::room::host_hostname(old);
        let deadline = Instant::now() + std::time::Duration::from_secs(3);
        loop {
            let starts = fs::read_to_string(directory.join("starts")).unwrap();
            if starts.lines().collect::<Vec<_>>() == [expected.as_str(), expected.as_str()] {
                break;
            }
            assert!(Instant::now() < deadline, "{starts}");
            thread::sleep(std::time::Duration::from_millis(10));
        }
        hub.leave_multiplayer();
        drop(hub);
        fs::remove_dir_all(directory).unwrap();
    }
}
