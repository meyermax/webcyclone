//! The saves of a person in another process of WebCyclone (AG-4, review A of stage 5, finding O2,
//! docs/decisions/0102): beyond the test of the finding, the same rule from the other sides.

use super::{
    codes,
    support::{World, agent, git},
};
use crate::{Changes, Kind, Layout, Repository, Scope, saves};

/// The repository of a second process on the directories of `world`.
fn other(world: &World) -> Repository {
    Repository::new(git(), Layout::separate(&world.settings, &world.data))
}

/// AG-4: a file the person saved in another process and the agent changed after it is the agent's edit: the save
/// holds for the bytes saved, not for the name.
#[test]
fn ag4_a_save_of_another_process_holds_for_the_bytes_it_saved() {
    let world = World::new();
    world.create_plugin("acme.mine", "acme.hello").unwrap();
    let main = "plugins/acme.mine/src/main.ts";
    world.write(main, "// the person\n");
    other(&world).saved_by_person(&world.path(main));
    world.write(main, "// the agent after the person\n");
    let applied = world
        .repo
        .commit_agent(&agent(), "Edit", "", &Scope::Plugin("acme.mine".into()))
        .unwrap();
    assert_eq!(applied.paths, [main]);
    assert_eq!(world.kinds()[0], Kind::Agent);
}

/// AG-4: the frozen snapshot a person made in the window Plugins of another process — a folder — is theirs; the saves
/// are taken by the next operation of any process and the file of the saves is emptied.
#[test]
fn ag4_a_folder_saved_in_another_process_is_theirs_and_the_saves_are_taken_once() {
    let world = World::new();
    world.create_plugin("acme.mine", "acme.hello").unwrap();
    world.write("plugins/acme.mine/frozen/frozen.toml", "version = 1\n");
    world.write("plugins/acme.mine/frozen/src/main.ts", "// frozen\n");
    other(&world).saved_by_person(&world.path("plugins/acme.mine/frozen"));
    let file = world.data.join("configuration.git").join(saves::SAVES);
    assert!(file.is_file(), "the save is on the disk");
    let committed =
        world
            .repo
            .commit_agent(&agent(), "Edit", "", &Scope::Plugin("acme.mine".into()));
    assert_eq!(committed.unwrap_err().code, codes::NOTHING);
    assert_eq!(world.kinds()[0], Kind::Found);
    assert!(!file.exists(), "taken by the operation");
}

/// AG-4, REL-1: the file of the saves keeps the latest save of each path and at most `saves::MOST` of them; a line
/// that is not a save is left out.
#[test]
fn ag4_rel1_the_saves_do_not_grow_without_a_bound() {
    let world = World::new();
    world.create_plugin("acme.mine", "acme.hello").unwrap();
    let repository = other(&world);
    for _ in 0..3 {
        repository.saved_by_person(&world.path("settings.toml"));
    }
    let file = world.data.join("configuration.git").join(saves::SAVES);
    assert_eq!(std::fs::read_to_string(&file).unwrap().lines().count(), 1);
    for number in 0..saves::MOST + 10 {
        let path = format!("plugins/acme.mine/src/file{number}.ts");
        world.write(&path, "x\n");
        repository.note_save(&world.path(&path));
    }
    let text = std::fs::read_to_string(&file).unwrap();
    assert_eq!(text.lines().count(), saves::MOST);
    assert!(!text.contains("settings.toml"), "the oldest went first");
    std::fs::write(&file, format!("{text}not a save\n")).unwrap();
    world.repo.record_found().unwrap();
    assert!(!file.exists());
}

/// AG-4, AR-4: the queue of a process says a save to the other processes from a thread of its own; its caller does
/// not wait for the lock that an operation of another process holds.
#[test]
fn ag4_ar4_the_queue_tells_a_save_without_waiting() {
    let world = World::new();
    world.create_plugin("acme.mine", "acme.hello").unwrap();
    let main = "plugins/acme.mine/src/main.ts";
    world.write(main, "// the person\n");
    let queue = Changes::start(other(&world));
    // An operation of the first process holds the lock between processes for a while.
    let held = std::fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(
            world
                .data
                .join("configuration.git")
                .join(crate::repository::LOCK),
        )
        .unwrap();
    held.lock().unwrap();
    let began = std::time::Instant::now();
    queue.saved_by_person(&world.path(main));
    assert!(began.elapsed() < std::time::Duration::from_millis(200));
    std::thread::sleep(std::time::Duration::from_millis(100));
    held.unlock().unwrap();
    let file = world.data.join("configuration.git").join(saves::SAVES);
    for _ in 0..200 {
        if file.is_file() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let committed =
        world
            .repo
            .commit_agent(&agent(), "Edit", "", &Scope::Plugin("acme.mine".into()));
    assert_eq!(committed.unwrap_err().code, codes::NOTHING);
}
