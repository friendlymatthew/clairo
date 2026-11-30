use anyhow::Result;

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);

    clairo::run(args.next())
}
