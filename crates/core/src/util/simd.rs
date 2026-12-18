//! Two-lane `f64` vector for the `simd-*` Cargo features. On wasm32 with `simd128` it is a
//! `v128`. On other targets it is a scalar pair with the same lane operations, so native tests
//! run the same lane code.

const WASM_SIMD: bool = cfg!(all(target_arch = "wasm32", target_feature = "simd128"));
pub(crate) const KERNEL: bool = WASM_SIMD && cfg!(feature = "simd-kernel");
pub(crate) const SPMV: bool = WASM_SIMD && cfg!(feature = "simd-spmv");

#[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
mod lanes {
    use core::arch::wasm32::*;
    use std::ops::{Add, Mul, Sub};

    #[derive(Clone, Copy)]
    pub(crate) struct F64x2(v128);

    impl F64x2 {
        #[inline(always)]
        pub(crate) fn splat(value: f64) -> Self {
            Self(f64x2_splat(value))
        }

        #[inline(always)]
        pub(crate) fn load(values: &[f64; 2]) -> Self {
            // SAFETY: `values` is 16 readable bytes. `v128_load` accepts any alignment.
            Self(unsafe { v128_load(values.as_ptr().cast()) })
        }

        #[inline(always)]
        pub(crate) fn store(self, values: &mut [f64; 2]) {
            // SAFETY: `values` is 16 writable bytes. `v128_store` accepts any alignment.
            unsafe { v128_store(values.as_mut_ptr().cast(), self.0) }
        }

        #[inline(always)]
        pub(crate) fn lanes(self) -> [f64; 2] {
            [
                f64x2_extract_lane::<0>(self.0),
                f64x2_extract_lane::<1>(self.0),
            ]
        }
    }

    impl Add for F64x2 {
        type Output = Self;
        #[inline(always)]
        fn add(self, other: Self) -> Self {
            Self(f64x2_add(self.0, other.0))
        }
    }

    impl Sub for F64x2 {
        type Output = Self;
        #[inline(always)]
        fn sub(self, other: Self) -> Self {
            Self(f64x2_sub(self.0, other.0))
        }
    }

    impl Mul for F64x2 {
        type Output = Self;
        #[inline(always)]
        fn mul(self, other: Self) -> Self {
            Self(f64x2_mul(self.0, other.0))
        }
    }
}

#[cfg(not(all(target_arch = "wasm32", target_feature = "simd128")))]
mod lanes {
    use std::ops::{Add, Mul, Sub};

    #[derive(Clone, Copy)]
    pub(crate) struct F64x2([f64; 2]);

    impl F64x2 {
        pub(crate) fn splat(value: f64) -> Self {
            Self([value; 2])
        }

        pub(crate) fn load(values: &[f64; 2]) -> Self {
            Self(*values)
        }

        pub(crate) fn store(self, values: &mut [f64; 2]) {
            *values = self.0;
        }

        pub(crate) fn lanes(self) -> [f64; 2] {
            self.0
        }
    }

    impl Add for F64x2 {
        type Output = Self;
        fn add(self, other: Self) -> Self {
            Self([self.0[0] + other.0[0], self.0[1] + other.0[1]])
        }
    }

    impl Sub for F64x2 {
        type Output = Self;
        fn sub(self, other: Self) -> Self {
            Self([self.0[0] - other.0[0], self.0[1] - other.0[1]])
        }
    }

    impl Mul for F64x2 {
        type Output = Self;
        fn mul(self, other: Self) -> Self {
            Self([self.0[0] * other.0[0], self.0[1] * other.0[1]])
        }
    }
}

pub(crate) use lanes::F64x2;

impl F64x2 {
    #[inline(always)]
    pub(crate) fn sum(self) -> f64 {
        let [a, b] = self.lanes();
        a + b
    }
}
