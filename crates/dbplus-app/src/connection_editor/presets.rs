//! Cloud presets of the connection editor (`CLOUD_PRESETS` in `ConnectionWindow.tsx`).

use dbplus_core::features::engines::Engine;

#[derive(Clone, Copy, Debug)]
pub struct CloudPreset {
    pub id: &'static str,
    pub provider: &'static str,
    pub label: &'static str,
    pub engine: Engine,
    pub port: i32,
    pub ssl_mode: &'static str,
    pub hint: &'static str,
}

const RDS_ENDPOINT: &str =
    "Use the RDS endpoint and optionally store the AWS CA bundle in the vault.";
const CLOUD_SQL: &str = "Use a public/private IP or DNS name whose certificate identity matches.";
const AZURE: &str = "Use the full Azure server hostname so certificate verification succeeds.";

pub const CLOUD_PRESETS: [CloudPreset; 13] = [
    CloudPreset { id: "aws-rds:postgres", provider: "aws-rds", label: "AWS RDS · PostgreSQL", engine: Engine::Postgres, port: 5432, ssl_mode: "verify-full", hint: RDS_ENDPOINT },
    CloudPreset { id: "aws-rds:mysql", provider: "aws-rds", label: "AWS RDS · MySQL", engine: Engine::Mysql, port: 3306, ssl_mode: "verify_identity", hint: RDS_ENDPOINT },
    CloudPreset { id: "cloud-sql:postgres", provider: "cloud-sql", label: "Google Cloud SQL · PostgreSQL", engine: Engine::Postgres, port: 5432, ssl_mode: "verify-full", hint: CLOUD_SQL },
    CloudPreset { id: "cloud-sql:mysql", provider: "cloud-sql", label: "Google Cloud SQL · MySQL", engine: Engine::Mysql, port: 3306, ssl_mode: "verify_identity", hint: CLOUD_SQL },
    CloudPreset { id: "azure:postgres", provider: "azure", label: "Azure Database · PostgreSQL", engine: Engine::Postgres, port: 5432, ssl_mode: "verify-full", hint: AZURE },
    CloudPreset { id: "azure:mysql", provider: "azure", label: "Azure Database · MySQL", engine: Engine::Mysql, port: 3306, ssl_mode: "verify_identity", hint: AZURE },
    CloudPreset { id: "neon:postgres", provider: "neon", label: "Neon · PostgreSQL", engine: Engine::Postgres, port: 5432, ssl_mode: "verify-full", hint: "Use the host and database from the Neon connection details; TLS identity checks stay enabled." },
    CloudPreset { id: "supabase:postgres", provider: "supabase", label: "Supabase · PostgreSQL", engine: Engine::Postgres, port: 5432, ssl_mode: "verify-full", hint: "Paste the connection string from Supabase → Connect, or enter the direct or pooler host. Full TLS verification needs Supabase’s CA certificate in the vault." },
    CloudPreset { id: "planetscale:mysql", provider: "planetscale", label: "PlanetScale · MySQL", engine: Engine::Mysql, port: 3306, ssl_mode: "verify_identity", hint: "Use the generated PlanetScale host and a dedicated vaulted credential." },
    CloudPreset { id: "aws-rds:mssql", provider: "aws-rds", label: "AWS RDS · SQL Server", engine: Engine::Mssql, port: 1433, ssl_mode: "required", hint: "Use the RDS endpoint and keep certificate verification enabled." },
    CloudPreset { id: "azure:mssql", provider: "azure", label: "Azure SQL Database", engine: Engine::Mssql, port: 1433, ssl_mode: "required", hint: "Use the complete *.database.windows.net server name and the target database." },
    CloudPreset { id: "aws-rds:oracle", provider: "aws-rds", label: "AWS RDS · Oracle", engine: Engine::Oracle, port: 1521, ssl_mode: "required", hint: "Enter the RDS Oracle service name and configure Oracle Net TLS in the installed client." },
    CloudPreset { id: "oracle-cloud:oracle", provider: "oracle-cloud", label: "Oracle Cloud Database", engine: Engine::Oracle, port: 1521, ssl_mode: "required", hint: "Enter the service name from the OCI connection details; wallet authentication remains a follow-up." },
];

pub fn by_id(id: &str) -> Option<&'static CloudPreset> {
    CLOUD_PRESETS.iter().find(|preset| preset.id == id)
}

/// The preset that matches a stored profile (provider and engine), if any.
pub fn matching(provider: Option<&str>, engine: Engine) -> Option<&'static CloudPreset> {
    let provider = provider?;
    CLOUD_PRESETS
        .iter()
        .find(|preset| preset.provider == provider && preset.engine == engine)
}

pub fn for_engine(engine: Engine) -> impl Iterator<Item = &'static CloudPreset> {
    CLOUD_PRESETS
        .iter()
        .filter(move |preset| preset.engine == engine)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_are_thirteen_presets_with_unique_ids() {
        let mut ids: Vec<_> = CLOUD_PRESETS.iter().map(|p| p.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 13);
    }

    #[test]
    fn every_preset_ssl_mode_is_valid_for_its_engine() {
        for preset in CLOUD_PRESETS {
            let modes = preset.engine.definition().tls_modes;
            assert!(
                modes.iter().any(|m| m.value == preset.ssl_mode),
                "{}: {}",
                preset.id,
                preset.ssl_mode
            );
        }
    }

    #[test]
    fn engine_filtering_and_profile_matching() {
        assert_eq!(for_engine(Engine::Postgres).count(), 5);
        assert_eq!(for_engine(Engine::Mysql).count(), 4);
        assert_eq!(for_engine(Engine::Sqlite).count(), 0);
        assert_eq!(
            matching(Some("neon"), Engine::Postgres).unwrap().id,
            "neon:postgres"
        );
        assert!(matching(Some("neon"), Engine::Mysql).is_none());
        assert!(matching(None, Engine::Postgres).is_none());
    }
}
