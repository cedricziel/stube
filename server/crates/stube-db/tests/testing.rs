//! The container path of the test harness, taken when
//! `STUBE_TEST_DATABASE_URL` is unset.

use std::str::FromStr;

use sqlx::postgres::{PgConnectOptions, PgConnection};
use sqlx::{Connection, Row};
use stube_db::testing::{TEST_DATABASE_URL, TestDb};
use testcontainers::bollard::errors::Error;
use testcontainers::bollard::query_parameters::ListContainersOptions;
use testcontainers::core::client::docker_client_instance;

#[tokio::test]
async fn container_listens_on_loopback_and_is_removed_on_drop() {
    // A named server means no container starts.
    if std::env::var_os(TEST_DATABASE_URL).is_some() {
        return;
    }
    let test_db = TestDb::new().await.unwrap();
    let admin = PgConnectOptions::from_str(test_db.admin_url()).unwrap();
    assert_eq!(admin.get_host(), "127.0.0.1");
    // Docker's own view: the URL says nothing about the other interfaces.
    let docker = docker_client_instance().await.unwrap();
    let (id, addresses) = docker
        .list_containers(None::<ListContainersOptions>)
        .await
        .unwrap()
        .into_iter()
        .find_map(|container| {
            let ports = container.ports?;
            ports
                .iter()
                .any(|p| p.public_port == Some(admin.get_port()))
                .then(|| {
                    let addresses: Vec<_> = ports.into_iter().filter_map(|p| p.ip).collect();
                    (container.id.unwrap(), addresses)
                })
        })
        .unwrap();
    assert_eq!(addresses, ["127.0.0.1"]);
    let mut conn = PgConnection::connect_with(&admin).await.unwrap();
    let row = sqlx::query(
        "SELECT current_setting('server_version_num')::int / 10000, \
         EXISTS (SELECT FROM pg_extension WHERE extname = 'vector')",
    )
    .fetch_one(&mut conn)
    .await
    .unwrap();
    assert_eq!(row.get::<i32, _>(0), 19);
    assert!(row.get::<bool, _>(1));
    // Throwaway data stays in memory, which keeps startup short on slow disks.
    let filesystem: String = sqlx::query_scalar(
        "SELECT split_part(line, ' ', 3) \
         FROM regexp_split_to_table(pg_read_file('/proc/mounts'), '\\n') AS line \
         WHERE strpos(current_setting('data_directory'), split_part(line, ' ', 2) || '/') = 1 \
         ORDER BY length(split_part(line, ' ', 2)) DESC LIMIT 1",
    )
    .fetch_one(&mut conn)
    .await
    .unwrap();
    assert_eq!(filesystem, "tmpfs");
    conn.close().await.unwrap();

    drop(test_db);

    assert!(PgConnection::connect_with(&admin).await.is_err());
    // Removed, not merely stopped.
    assert!(matches!(
        docker.inspect_container(&id, None).await,
        Err(Error::DockerResponseServerError {
            status_code: 404,
            ..
        })
    ));
}
