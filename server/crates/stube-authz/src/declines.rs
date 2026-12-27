//! Members who left a share with the household (`core.share_declines`). Every query that
//! lets a household share grant somebody leaves their row out.

/// The SQL condition for a query over `core.authz_tuples` whose `$1` is the household and
/// whose `$ids` parameter holds the ids of the subject set, the account's among them.
macro_rules! not_left {
    ($ids:literal) => {
        concat!(
            " AND (authz_tuples.subject_type <> 'core/household' OR NOT EXISTS (\
               SELECT 1 FROM core.share_declines d WHERE d.household_id = $1 \
                 AND d.tuple_id = authz_tuples.id AND d.account_id = ANY(",
            $ids,
            "))) "
        )
    };
}

pub(crate) use not_left;
