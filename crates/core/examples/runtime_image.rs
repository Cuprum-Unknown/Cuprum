use cuprum_core::{
    profiles::{ProfileStore, generations::runtime_image},
    store::Store,
};
use std::{env, io, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [game, app_data, profile, store, output, rest @ ..] = args.as_slice() else {
        return Err(io::Error::other(
            "usage: runtime_image <game> <app-data> <profile-name> <store> <existing-output-directory> [--from-runtime <previous-runtime-id>]",
        ).into());
    };
    let previous = match rest {
        [] => None,
        [flag, id] if flag == "--from-runtime" => Some(
            id.to_str()
                .ok_or_else(|| io::Error::other("invalid previous runtime ID"))?,
        ),
        _ => return Err(io::Error::other("expected --from-runtime <previous-runtime-id>").into()),
    };
    let profiles = ProfileStore::new(PathBuf::from(app_data));
    let name = profile
        .to_str()
        .ok_or_else(|| io::Error::other("invalid profile name"))?;
    let profile = profiles
        .load(name)
        .ok_or_else(|| io::Error::other(format!("profile {name:?} was not found")))?;
    let executable = runtime_image::build(
        &PathBuf::from(game),
        &PathBuf::from(output),
        &profile,
        &Store::new(PathBuf::from(store)),
        previous,
    )?;
    println!("{}", executable.display());
    Ok(())
}
