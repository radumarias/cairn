/// The command line needs a title and a body.
pub fn check_args(args: &[String]) -> Result<(), String> {
    if args.len() != 2 {
        return Err("usage: notes-cli <title> <body>".into());
    }
    Ok(())
}
