use std::error::Error;

fn main() -> Result<(), Box<dyn Error>> {
    match dotenvy::dotenv() {
        Ok(_) => {}
        Err(error) if error.not_found() => {}
        Err(_) => return Err("could not load .env".into()),
    }

    tokio::runtime::Runtime::new()?.block_on(payra::serve())
}
