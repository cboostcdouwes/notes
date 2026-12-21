# Fixture design

## Alpha API

```rust
// Settled names: Api, Settings, Missing.
pub trait Api {
    fn run(&self) -> u32;
    fn stop(&self);
}

pub struct Settings {
    pub speed: u32,
}

pub fn make(level: u64) -> Inner;
```

## TODO: section about gamma
