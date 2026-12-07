use cuprum_core::{
    profiles::catalog::{ModVersion, ProfileCatalog, RuntimeSelection},
    store::Store,
};
use std::{env, fs, io, path::Path};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [data, command, rest @ ..] = args.as_slice() else {
        return Err(io::Error::other("usage: profile_catalog <app-data> <list|create|rename|entries|register|build|select|selected|launch> ...").into());
    };
    let catalog = ProfileCatalog::new(data);
    match (command.as_str(), rest) {
        ("list", []) => println!("{}", serde_json::to_string_pretty(&catalog.load()?)?),
        ("create", [name]) => println!("{}", catalog.create_profile(name.clone())?),
        ("rename", [profile, name]) => catalog.rename_profile(profile, name.clone())?,
        ("entries", [profile, json]) => {
            let entries: Vec<ModVersion> = serde_json::from_slice(&fs::read(json)?)?;
            catalog.set_entries(profile, entries)?;
        }
        ("register", [game]) => println!("{}", catalog.register_installation(Path::new(game))?),
        ("build", [install, profile, store, previous @ ..]) if previous.len() <= 1 => {
            let id = catalog.build_runtime(
                install,
                profile,
                &Store::new(store.into()),
                previous.first().map(String::as_str),
            )?;
            println!("{id}");
        }
        ("select", [install, profile, runtime]) => {
            let launch = catalog.select_runtime(
                install,
                RuntimeSelection {
                    profile_id: profile.clone(),
                    runtime_id: runtime.clone(),
                },
            )?;
            println!("{}", serde_json::to_string_pretty(&launch)?);
        }
        ("selected", [install]) => {
            if let Some(launch) = catalog.selected_launch(install)? {
                println!("{}", serde_json::to_string_pretty(&launch)?);
            }
        }
        ("launch", [install]) => {
            let launch = catalog
                .selected_launch(install)?
                .ok_or_else(|| io::Error::other("this installation has no selected runtime"))?;
            let game = launch
                .executable
                .parent()
                .ok_or_else(|| io::Error::other("game executable has no directory"))?;
            println!("{}", cuprum_core::launch::launch_game(game)?);
        }
        _ => return Err(io::Error::other("invalid command or argument count").into()),
    }
    Ok(())
}
