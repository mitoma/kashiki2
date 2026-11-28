use std::sync::{LazyLock, Mutex};

use rand::{RngExt, SeedableRng, rngs::StdRng};

/// `set_random_seed` で固定されたシードから派生させる乱数列。None のときは OS の乱数を使う。
static SEEDED: LazyLock<Mutex<Option<StdRng>>> = LazyLock::new(|| Mutex::new(None));

/// 演出用の乱数を固定シードで再現できるようにする。E2E など描画結果を比較する用途で使う。
/// None を渡すと OS の乱数に戻る。
pub fn set_random_seed(seed: Option<u64>) {
    *SEEDED.lock().unwrap() = seed.map(StdRng::seed_from_u64);
}

/// 演出用の乱数生成器を返す。シード固定中は呼び出し順に応じて決定的な系列になる。
pub fn rng() -> StdRng {
    let seed = match SEEDED.lock().unwrap().as_mut() {
        Some(seeded) => seeded.random::<u64>(),
        None => rand::random::<u64>(),
    };
    StdRng::seed_from_u64(seed)
}
