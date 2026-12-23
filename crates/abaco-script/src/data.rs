// SPDX-License-Identifier: MIT OR Apache-2.0
//! The elements of an array, shared until somebody writes to them. Reading a variable hands its
//! value on, so without this every `x(i)` in a loop copied the whole of `x`.

use std::ops::{Deref, DerefMut};
use std::sync::Arc;

/// Below this many elements a copy costs less than sharing does.
const SMALL: usize = 32;

/// A `Vec` whose copies are free: large ones share their elements until one of them changes.
pub struct Data<T>(Repr<T>);

enum Repr<T> {
    Own(Vec<T>),
    Shared(Arc<Vec<T>>),
}

impl<T> From<Vec<T>> for Data<T> {
    fn from(v: Vec<T>) -> Data<T> {
        Data(if v.len() < SMALL {
            Repr::Own(v)
        } else {
            Repr::Shared(Arc::new(v))
        })
    }
}

impl<T: Clone> From<Data<T>> for Vec<T> {
    fn from(d: Data<T>) -> Vec<T> {
        match d.0 {
            Repr::Own(v) => v,
            Repr::Shared(v) => Arc::try_unwrap(v).unwrap_or_else(|v| v.as_ref().clone()),
        }
    }
}

impl<T: Clone> Data<T> {
    /// The elements, copied only when somebody else still holds them.
    pub fn into_vec(self) -> Vec<T> {
        self.into()
    }
}

impl<T: Clone> Clone for Data<T> {
    fn clone(&self) -> Data<T> {
        match &self.0 {
            Repr::Own(v) => v.clone().into(),
            Repr::Shared(v) => Data(Repr::Shared(Arc::clone(v))),
        }
    }
}

impl<T> Deref for Data<T> {
    type Target = Vec<T>;
    fn deref(&self) -> &Vec<T> {
        match &self.0 {
            Repr::Own(v) => v,
            Repr::Shared(v) => v,
        }
    }
}

impl<T: Clone> DerefMut for Data<T> {
    fn deref_mut(&mut self) -> &mut Vec<T> {
        // An array that grew past the small size is shared from its next change on.
        if let Repr::Own(v) = &mut self.0 {
            if v.len() >= SMALL {
                self.0 = Repr::Shared(Arc::new(std::mem::take(v)));
            }
        }
        match &mut self.0 {
            Repr::Own(v) => v,
            Repr::Shared(v) => Arc::make_mut(v),
        }
    }
}

impl<T> Default for Data<T> {
    fn default() -> Data<T> {
        Data(Repr::Own(Vec::new()))
    }
}

impl<T: std::fmt::Debug> std::fmt::Debug for Data<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.deref().fmt(f)
    }
}

impl<T: PartialEq> PartialEq for Data<T> {
    fn eq(&self, other: &Data<T>) -> bool {
        self.deref() == other.deref()
    }
}

impl<T: PartialEq> PartialEq<Vec<T>> for Data<T> {
    fn eq(&self, other: &Vec<T>) -> bool {
        self.deref() == other
    }
}

impl<T: PartialEq, const N: usize> PartialEq<[T; N]> for Data<T> {
    fn eq(&self, other: &[T; N]) -> bool {
        self.as_slice() == other
    }
}

impl<T> FromIterator<T> for Data<T> {
    fn from_iter<I: IntoIterator<Item = T>>(iter: I) -> Data<T> {
        iter.into_iter().collect::<Vec<T>>().into()
    }
}

impl<T: Clone> IntoIterator for Data<T> {
    type Item = T;
    type IntoIter = std::vec::IntoIter<T>;
    fn into_iter(self) -> Self::IntoIter {
        self.into_vec().into_iter()
    }
}

impl<'a, T> IntoIterator for &'a Data<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<'a, T: Clone> IntoIterator for &'a mut Data<T> {
    type Item = &'a mut T;
    type IntoIter = std::slice::IterMut<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_large_copy_shares_its_elements_until_one_side_changes() {
        let a: Data<f64> = vec![1.0; 1000].into();
        let mut b = a.clone();
        assert_eq!(a.as_ptr(), b.as_ptr(), "a copy is free");
        b[3] = 2.0;
        assert_ne!(a.as_ptr(), b.as_ptr());
        assert_eq!((a[3], b[3]), (1.0, 2.0), "the other side keeps its own");
        let at = b.as_ptr();
        b[4] = 5.0;
        assert_eq!(b.as_ptr(), at, "the only holder writes in place");
    }

    #[test]
    fn an_array_that_grows_ends_up_shared() {
        let mut a: Data<f64> = Data::default();
        for i in 0..100 {
            a.push(f64::from(i));
        }
        assert_eq!(a.clone().as_ptr(), a.as_ptr());
        assert_eq!(a.into_vec().len(), 100);
    }
}
