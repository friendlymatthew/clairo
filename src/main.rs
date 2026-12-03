use anyhow::Result;

fn main() -> Result<()> {
    dotenvy::dotenv()?;

    let mut args = std::env::args().skip(1);

    let fp = args.next();

    let secret = if let Some(f) = args.next()
        && f.as_str() == "--no-hash"
    {
        None
    } else {
        std::env::vars()
            .find(|(k, _)| k.as_str() == "SECRET")
            .map(|(_, v)| v)
    };

    clairo::run(fp, secret)
}
