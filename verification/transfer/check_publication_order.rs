//! Run bounded.sh to check these production functions.
#[path = "../../src/transfer/edges.rs"]
mod edges;
#[path = "../../src/transfer/extent.rs"]
mod extent;
use edges::*;

#[kani::proof]
fn publication_order() {
    use std::cell::Cell;
    use PublicationError::*;
    let [write, sync, link, cleanup, directory]: [bool; 5] = kani::any();
    let stage = Cell::new(0);
    let visible = Cell::new(false);
    let result = publish(
        (),
        |_| {
            assert!(stage.replace(1) == 0);
            write.then_some(()).ok_or(1)
        },
        |_| {
            assert!(write && stage.replace(2) == 1);
            sync.then_some(()).ok_or(2)
        },
        || {
            assert!(write && sync && stage.replace(3) == 2);
            visible.set(link);
            link.then_some(()).ok_or(3)
        },
        || {
            let old = stage.replace(4);
            assert!(
                old == if !write {
                    1
                } else if !sync {
                    2
                } else {
                    3
                }
            );
            cleanup.then_some(()).ok_or(4)
        },
        || {
            assert!(visible.get() && stage.replace(5) == 4);
            directory.then_some(()).ok_or(5)
        },
    );
    assert!(visible.get() == (write && sync && link));
    assert!(stage.get() == if visible.get() { 5 } else { 4 });
    let expected = if !write {
        Err(Unpublished(1))
    } else if !sync {
        Err(Unpublished(2))
    } else if !link {
        Err(Unpublished(3))
    } else if !directory {
        Err(Durability(5))
    } else if !cleanup {
        Err(Cleanup(4))
    } else {
        Ok(())
    };
    assert!(result == expected);
}

// Abstract the exclusive-link syscall as an atomic create-if-absent operation.
// The rival can win before our link or try immediately after it. The bytes
// represent an arbitrary observation of each file at the same offset.
#[kani::proof]
fn no_clobber() {
    use std::cell::Cell;
    let [write, sync, link, cleanup, directory, before, after]: [bool; 7] = kani::any();
    let (ours, rival): (u8, u8) = kani::any();
    let name = Cell::new(before.then_some(rival));
    let staged = Cell::new(None);
    let flushed = Cell::new(false);
    let result = publish(
        (),
        |_| {
            if write {
                staged.set(Some(ours));
            }
            write.then_some(()).ok_or(())
        },
        |_| {
            flushed.set(sync);
            sync.then_some(()).ok_or(())
        },
        || {
            if !link || name.get().is_some() {
                return Err(());
            }
            assert!(flushed.get());
            name.set(staged.get());
            Ok(())
        },
        || {
            if after && name.get().is_none() {
                name.set(Some(rival));
            }
            if cleanup {
                staged.set(None);
            }
            cleanup.then_some(()).ok_or(())
        },
        || directory.then_some(()).ok_or(()),
    );
    let installed = write && sync && link && !before;
    let expected = if installed { Some(ours) } else { (before || after).then_some(rival) };
    assert!(name.get() == expected);
    assert!(result.is_ok() == (installed && cleanup && directory));
    assert!(matches!(result, Err(PublicationError::Unpublished(()))) == !installed);
    assert!(staged.get().is_some() == (write && !cleanup));
}
