// @generated
impl serde::Serialize for AcpAgentSpec {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.id.is_empty() {
            len += 1;
        }
        if !self.name.is_empty() {
            len += 1;
        }
        if !self.command.is_empty() {
            len += 1;
        }
        if !self.args.is_empty() {
            len += 1;
        }
        if !self.env.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.AcpAgentSpec", len)?;
        if !self.id.is_empty() {
            struct_ser.serialize_field("id", &self.id)?;
        }
        if !self.name.is_empty() {
            struct_ser.serialize_field("name", &self.name)?;
        }
        if !self.command.is_empty() {
            struct_ser.serialize_field("command", &self.command)?;
        }
        if !self.args.is_empty() {
            struct_ser.serialize_field("args", &self.args)?;
        }
        if !self.env.is_empty() {
            struct_ser.serialize_field("env", &self.env)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for AcpAgentSpec {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "id",
            "name",
            "command",
            "args",
            "env",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Id,
            Name,
            Command,
            Args,
            Env,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "id" => Ok(GeneratedField::Id),
                            "name" => Ok(GeneratedField::Name),
                            "command" => Ok(GeneratedField::Command),
                            "args" => Ok(GeneratedField::Args),
                            "env" => Ok(GeneratedField::Env),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = AcpAgentSpec;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.AcpAgentSpec")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<AcpAgentSpec, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut id__ = None;
                let mut name__ = None;
                let mut command__ = None;
                let mut args__ = None;
                let mut env__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Id => {
                            if id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("id"));
                            }
                            id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Name => {
                            if name__.is_some() {
                                return Err(serde::de::Error::duplicate_field("name"));
                            }
                            name__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Command => {
                            if command__.is_some() {
                                return Err(serde::de::Error::duplicate_field("command"));
                            }
                            command__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Args => {
                            if args__.is_some() {
                                return Err(serde::de::Error::duplicate_field("args"));
                            }
                            args__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Env => {
                            if env__.is_some() {
                                return Err(serde::de::Error::duplicate_field("env"));
                            }
                            env__ = Some(
                                map_.next_value::<std::collections::HashMap<_, _>>()?
                            );
                        }
                    }
                }
                Ok(AcpAgentSpec {
                    id: id__.unwrap_or_default(),
                    name: name__.unwrap_or_default(),
                    command: command__.unwrap_or_default(),
                    args: args__.unwrap_or_default(),
                    env: env__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.AcpAgentSpec", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ArtifactMeta {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.id.is_empty() {
            len += 1;
        }
        if !self.run_id.is_empty() {
            len += 1;
        }
        if !self.filename.is_empty() {
            len += 1;
        }
        if !self.mime_type.is_empty() {
            len += 1;
        }
        if self.size_bytes != 0 {
            len += 1;
        }
        if !self.sha256.is_empty() {
            len += 1;
        }
        if !self.download_url.is_empty() {
            len += 1;
        }
        if self.expires_at_unix_ms != 0 {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.ArtifactMeta", len)?;
        if !self.id.is_empty() {
            struct_ser.serialize_field("id", &self.id)?;
        }
        if !self.run_id.is_empty() {
            struct_ser.serialize_field("runId", &self.run_id)?;
        }
        if !self.filename.is_empty() {
            struct_ser.serialize_field("filename", &self.filename)?;
        }
        if !self.mime_type.is_empty() {
            struct_ser.serialize_field("mimeType", &self.mime_type)?;
        }
        if self.size_bytes != 0 {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("sizeBytes", ToString::to_string(&self.size_bytes).as_str())?;
        }
        if !self.sha256.is_empty() {
            struct_ser.serialize_field("sha256", &self.sha256)?;
        }
        if !self.download_url.is_empty() {
            struct_ser.serialize_field("downloadUrl", &self.download_url)?;
        }
        if self.expires_at_unix_ms != 0 {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("expiresAtUnixMs", ToString::to_string(&self.expires_at_unix_ms).as_str())?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ArtifactMeta {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "id",
            "run_id",
            "runId",
            "filename",
            "mime_type",
            "mimeType",
            "size_bytes",
            "sizeBytes",
            "sha256",
            "download_url",
            "downloadUrl",
            "expires_at_unix_ms",
            "expiresAtUnixMs",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Id,
            RunId,
            Filename,
            MimeType,
            SizeBytes,
            Sha256,
            DownloadUrl,
            ExpiresAtUnixMs,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "id" => Ok(GeneratedField::Id),
                            "runId" | "run_id" => Ok(GeneratedField::RunId),
                            "filename" => Ok(GeneratedField::Filename),
                            "mimeType" | "mime_type" => Ok(GeneratedField::MimeType),
                            "sizeBytes" | "size_bytes" => Ok(GeneratedField::SizeBytes),
                            "sha256" => Ok(GeneratedField::Sha256),
                            "downloadUrl" | "download_url" => Ok(GeneratedField::DownloadUrl),
                            "expiresAtUnixMs" | "expires_at_unix_ms" => Ok(GeneratedField::ExpiresAtUnixMs),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ArtifactMeta;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ArtifactMeta")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ArtifactMeta, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut id__ = None;
                let mut run_id__ = None;
                let mut filename__ = None;
                let mut mime_type__ = None;
                let mut size_bytes__ = None;
                let mut sha256__ = None;
                let mut download_url__ = None;
                let mut expires_at_unix_ms__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Id => {
                            if id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("id"));
                            }
                            id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::RunId => {
                            if run_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("runId"));
                            }
                            run_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Filename => {
                            if filename__.is_some() {
                                return Err(serde::de::Error::duplicate_field("filename"));
                            }
                            filename__ = Some(map_.next_value()?);
                        }
                        GeneratedField::MimeType => {
                            if mime_type__.is_some() {
                                return Err(serde::de::Error::duplicate_field("mimeType"));
                            }
                            mime_type__ = Some(map_.next_value()?);
                        }
                        GeneratedField::SizeBytes => {
                            if size_bytes__.is_some() {
                                return Err(serde::de::Error::duplicate_field("sizeBytes"));
                            }
                            size_bytes__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::Sha256 => {
                            if sha256__.is_some() {
                                return Err(serde::de::Error::duplicate_field("sha256"));
                            }
                            sha256__ = Some(map_.next_value()?);
                        }
                        GeneratedField::DownloadUrl => {
                            if download_url__.is_some() {
                                return Err(serde::de::Error::duplicate_field("downloadUrl"));
                            }
                            download_url__ = Some(map_.next_value()?);
                        }
                        GeneratedField::ExpiresAtUnixMs => {
                            if expires_at_unix_ms__.is_some() {
                                return Err(serde::de::Error::duplicate_field("expiresAtUnixMs"));
                            }
                            expires_at_unix_ms__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                    }
                }
                Ok(ArtifactMeta {
                    id: id__.unwrap_or_default(),
                    run_id: run_id__.unwrap_or_default(),
                    filename: filename__.unwrap_or_default(),
                    mime_type: mime_type__.unwrap_or_default(),
                    size_bytes: size_bytes__.unwrap_or_default(),
                    sha256: sha256__.unwrap_or_default(),
                    download_url: download_url__.unwrap_or_default(),
                    expires_at_unix_ms: expires_at_unix_ms__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ArtifactMeta", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for CancelRunRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.run_id.is_empty() {
            len += 1;
        }
        if !self.reason.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.CancelRunRequest", len)?;
        if !self.run_id.is_empty() {
            struct_ser.serialize_field("runId", &self.run_id)?;
        }
        if !self.reason.is_empty() {
            struct_ser.serialize_field("reason", &self.reason)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for CancelRunRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "run_id",
            "runId",
            "reason",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            RunId,
            Reason,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "runId" | "run_id" => Ok(GeneratedField::RunId),
                            "reason" => Ok(GeneratedField::Reason),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = CancelRunRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.CancelRunRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<CancelRunRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut run_id__ = None;
                let mut reason__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::RunId => {
                            if run_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("runId"));
                            }
                            run_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Reason => {
                            if reason__.is_some() {
                                return Err(serde::de::Error::duplicate_field("reason"));
                            }
                            reason__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(CancelRunRequest {
                    run_id: run_id__.unwrap_or_default(),
                    reason: reason__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.CancelRunRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for CancelRunResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.ok {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.CancelRunResponse", len)?;
        if self.ok {
            struct_ser.serialize_field("ok", &self.ok)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for CancelRunResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "ok",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Ok,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "ok" => Ok(GeneratedField::Ok),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = CancelRunResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.CancelRunResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<CancelRunResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut ok__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Ok => {
                            if ok__.is_some() {
                                return Err(serde::de::Error::duplicate_field("ok"));
                            }
                            ok__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(CancelRunResponse {
                    ok: ok__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.CancelRunResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ChatMessage {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.id.is_empty() {
            len += 1;
        }
        if !self.role.is_empty() {
            len += 1;
        }
        if !self.blocks.is_empty() {
            len += 1;
        }
        if self.created_at_unix_ms != 0 {
            len += 1;
        }
        if self.synthetic {
            len += 1;
        }
        if !self.compacted_request.is_empty() {
            len += 1;
        }
        if !self.compacted_images.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.ChatMessage", len)?;
        if !self.id.is_empty() {
            struct_ser.serialize_field("id", &self.id)?;
        }
        if !self.role.is_empty() {
            struct_ser.serialize_field("role", &self.role)?;
        }
        if !self.blocks.is_empty() {
            struct_ser.serialize_field("blocks", &self.blocks)?;
        }
        if self.created_at_unix_ms != 0 {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("createdAtUnixMs", ToString::to_string(&self.created_at_unix_ms).as_str())?;
        }
        if self.synthetic {
            struct_ser.serialize_field("synthetic", &self.synthetic)?;
        }
        if !self.compacted_request.is_empty() {
            struct_ser.serialize_field("compactedRequest", &self.compacted_request)?;
        }
        if !self.compacted_images.is_empty() {
            struct_ser.serialize_field("compactedImages", &self.compacted_images)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ChatMessage {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "id",
            "role",
            "blocks",
            "created_at_unix_ms",
            "createdAtUnixMs",
            "synthetic",
            "compacted_request",
            "compactedRequest",
            "compacted_images",
            "compactedImages",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Id,
            Role,
            Blocks,
            CreatedAtUnixMs,
            Synthetic,
            CompactedRequest,
            CompactedImages,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "id" => Ok(GeneratedField::Id),
                            "role" => Ok(GeneratedField::Role),
                            "blocks" => Ok(GeneratedField::Blocks),
                            "createdAtUnixMs" | "created_at_unix_ms" => Ok(GeneratedField::CreatedAtUnixMs),
                            "synthetic" => Ok(GeneratedField::Synthetic),
                            "compactedRequest" | "compacted_request" => Ok(GeneratedField::CompactedRequest),
                            "compactedImages" | "compacted_images" => Ok(GeneratedField::CompactedImages),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ChatMessage;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ChatMessage")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ChatMessage, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut id__ = None;
                let mut role__ = None;
                let mut blocks__ = None;
                let mut created_at_unix_ms__ = None;
                let mut synthetic__ = None;
                let mut compacted_request__ = None;
                let mut compacted_images__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Id => {
                            if id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("id"));
                            }
                            id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Role => {
                            if role__.is_some() {
                                return Err(serde::de::Error::duplicate_field("role"));
                            }
                            role__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Blocks => {
                            if blocks__.is_some() {
                                return Err(serde::de::Error::duplicate_field("blocks"));
                            }
                            blocks__ = Some(map_.next_value()?);
                        }
                        GeneratedField::CreatedAtUnixMs => {
                            if created_at_unix_ms__.is_some() {
                                return Err(serde::de::Error::duplicate_field("createdAtUnixMs"));
                            }
                            created_at_unix_ms__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::Synthetic => {
                            if synthetic__.is_some() {
                                return Err(serde::de::Error::duplicate_field("synthetic"));
                            }
                            synthetic__ = Some(map_.next_value()?);
                        }
                        GeneratedField::CompactedRequest => {
                            if compacted_request__.is_some() {
                                return Err(serde::de::Error::duplicate_field("compactedRequest"));
                            }
                            compacted_request__ = Some(map_.next_value()?);
                        }
                        GeneratedField::CompactedImages => {
                            if compacted_images__.is_some() {
                                return Err(serde::de::Error::duplicate_field("compactedImages"));
                            }
                            compacted_images__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(ChatMessage {
                    id: id__.unwrap_or_default(),
                    role: role__.unwrap_or_default(),
                    blocks: blocks__.unwrap_or_default(),
                    created_at_unix_ms: created_at_unix_ms__.unwrap_or_default(),
                    synthetic: synthetic__.unwrap_or_default(),
                    compacted_request: compacted_request__.unwrap_or_default(),
                    compacted_images: compacted_images__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ChatMessage", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for CheckWorkerUpdatesRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.check_remote {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.CheckWorkerUpdatesRequest", len)?;
        if self.check_remote {
            struct_ser.serialize_field("checkRemote", &self.check_remote)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for CheckWorkerUpdatesRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "check_remote",
            "checkRemote",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            CheckRemote,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "checkRemote" | "check_remote" => Ok(GeneratedField::CheckRemote),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = CheckWorkerUpdatesRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.CheckWorkerUpdatesRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<CheckWorkerUpdatesRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut check_remote__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::CheckRemote => {
                            if check_remote__.is_some() {
                                return Err(serde::de::Error::duplicate_field("checkRemote"));
                            }
                            check_remote__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(CheckWorkerUpdatesRequest {
                    check_remote: check_remote__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.CheckWorkerUpdatesRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for CheckWorkerUpdatesResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.latest_version.is_empty() {
            len += 1;
        }
        if !self.latest_commit.is_empty() {
            len += 1;
        }
        if !self.workers.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.CheckWorkerUpdatesResponse", len)?;
        if !self.latest_version.is_empty() {
            struct_ser.serialize_field("latestVersion", &self.latest_version)?;
        }
        if !self.latest_commit.is_empty() {
            struct_ser.serialize_field("latestCommit", &self.latest_commit)?;
        }
        if !self.workers.is_empty() {
            struct_ser.serialize_field("workers", &self.workers)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for CheckWorkerUpdatesResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "latest_version",
            "latestVersion",
            "latest_commit",
            "latestCommit",
            "workers",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            LatestVersion,
            LatestCommit,
            Workers,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "latestVersion" | "latest_version" => Ok(GeneratedField::LatestVersion),
                            "latestCommit" | "latest_commit" => Ok(GeneratedField::LatestCommit),
                            "workers" => Ok(GeneratedField::Workers),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = CheckWorkerUpdatesResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.CheckWorkerUpdatesResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<CheckWorkerUpdatesResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut latest_version__ = None;
                let mut latest_commit__ = None;
                let mut workers__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::LatestVersion => {
                            if latest_version__.is_some() {
                                return Err(serde::de::Error::duplicate_field("latestVersion"));
                            }
                            latest_version__ = Some(map_.next_value()?);
                        }
                        GeneratedField::LatestCommit => {
                            if latest_commit__.is_some() {
                                return Err(serde::de::Error::duplicate_field("latestCommit"));
                            }
                            latest_commit__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Workers => {
                            if workers__.is_some() {
                                return Err(serde::de::Error::duplicate_field("workers"));
                            }
                            workers__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(CheckWorkerUpdatesResponse {
                    latest_version: latest_version__.unwrap_or_default(),
                    latest_commit: latest_commit__.unwrap_or_default(),
                    workers: workers__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.CheckWorkerUpdatesResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for CompleteChatGptOAuthRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.profile_id.is_empty() {
            len += 1;
        }
        if !self.state.is_empty() {
            len += 1;
        }
        if !self.code.is_empty() {
            len += 1;
        }
        if !self.client_id.is_empty() {
            len += 1;
        }
        if !self.scope.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.CompleteChatGptOAuthRequest", len)?;
        if !self.profile_id.is_empty() {
            struct_ser.serialize_field("profileId", &self.profile_id)?;
        }
        if !self.state.is_empty() {
            struct_ser.serialize_field("state", &self.state)?;
        }
        if !self.code.is_empty() {
            struct_ser.serialize_field("code", &self.code)?;
        }
        if !self.client_id.is_empty() {
            struct_ser.serialize_field("clientId", &self.client_id)?;
        }
        if !self.scope.is_empty() {
            struct_ser.serialize_field("scope", &self.scope)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for CompleteChatGptOAuthRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "profile_id",
            "profileId",
            "state",
            "code",
            "client_id",
            "clientId",
            "scope",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            ProfileId,
            State,
            Code,
            ClientId,
            Scope,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "profileId" | "profile_id" => Ok(GeneratedField::ProfileId),
                            "state" => Ok(GeneratedField::State),
                            "code" => Ok(GeneratedField::Code),
                            "clientId" | "client_id" => Ok(GeneratedField::ClientId),
                            "scope" => Ok(GeneratedField::Scope),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = CompleteChatGptOAuthRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.CompleteChatGptOAuthRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<CompleteChatGptOAuthRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut profile_id__ = None;
                let mut state__ = None;
                let mut code__ = None;
                let mut client_id__ = None;
                let mut scope__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::ProfileId => {
                            if profile_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("profileId"));
                            }
                            profile_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::State => {
                            if state__.is_some() {
                                return Err(serde::de::Error::duplicate_field("state"));
                            }
                            state__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Code => {
                            if code__.is_some() {
                                return Err(serde::de::Error::duplicate_field("code"));
                            }
                            code__ = Some(map_.next_value()?);
                        }
                        GeneratedField::ClientId => {
                            if client_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("clientId"));
                            }
                            client_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Scope => {
                            if scope__.is_some() {
                                return Err(serde::de::Error::duplicate_field("scope"));
                            }
                            scope__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(CompleteChatGptOAuthRequest {
                    profile_id: profile_id__.unwrap_or_default(),
                    state: state__.unwrap_or_default(),
                    code: code__.unwrap_or_default(),
                    client_id: client_id__.unwrap_or_default(),
                    scope: scope__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.CompleteChatGptOAuthRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for CompleteChatGptOAuthResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.profile.is_some() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.CompleteChatGptOAuthResponse", len)?;
        if let Some(v) = self.profile.as_ref() {
            struct_ser.serialize_field("profile", v)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for CompleteChatGptOAuthResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "profile",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Profile,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "profile" => Ok(GeneratedField::Profile),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = CompleteChatGptOAuthResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.CompleteChatGptOAuthResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<CompleteChatGptOAuthResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut profile__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Profile => {
                            if profile__.is_some() {
                                return Err(serde::de::Error::duplicate_field("profile"));
                            }
                            profile__ = map_.next_value()?;
                        }
                    }
                }
                Ok(CompleteChatGptOAuthResponse {
                    profile: profile__,
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.CompleteChatGptOAuthResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for CompleteGitHubAppInstallRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.state.is_empty() {
            len += 1;
        }
        if !self.installation_id.is_empty() {
            len += 1;
        }
        if !self.setup_action.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.CompleteGitHubAppInstallRequest", len)?;
        if !self.state.is_empty() {
            struct_ser.serialize_field("state", &self.state)?;
        }
        if !self.installation_id.is_empty() {
            struct_ser.serialize_field("installationId", &self.installation_id)?;
        }
        if !self.setup_action.is_empty() {
            struct_ser.serialize_field("setupAction", &self.setup_action)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for CompleteGitHubAppInstallRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "state",
            "installation_id",
            "installationId",
            "setup_action",
            "setupAction",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            State,
            InstallationId,
            SetupAction,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "state" => Ok(GeneratedField::State),
                            "installationId" | "installation_id" => Ok(GeneratedField::InstallationId),
                            "setupAction" | "setup_action" => Ok(GeneratedField::SetupAction),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = CompleteGitHubAppInstallRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.CompleteGitHubAppInstallRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<CompleteGitHubAppInstallRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut state__ = None;
                let mut installation_id__ = None;
                let mut setup_action__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::State => {
                            if state__.is_some() {
                                return Err(serde::de::Error::duplicate_field("state"));
                            }
                            state__ = Some(map_.next_value()?);
                        }
                        GeneratedField::InstallationId => {
                            if installation_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("installationId"));
                            }
                            installation_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::SetupAction => {
                            if setup_action__.is_some() {
                                return Err(serde::de::Error::duplicate_field("setupAction"));
                            }
                            setup_action__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(CompleteGitHubAppInstallRequest {
                    state: state__.unwrap_or_default(),
                    installation_id: installation_id__.unwrap_or_default(),
                    setup_action: setup_action__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.CompleteGitHubAppInstallRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for CompleteGitHubAppInstallResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.status.is_some() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.CompleteGitHubAppInstallResponse", len)?;
        if let Some(v) = self.status.as_ref() {
            struct_ser.serialize_field("status", v)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for CompleteGitHubAppInstallResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "status",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Status,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "status" => Ok(GeneratedField::Status),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = CompleteGitHubAppInstallResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.CompleteGitHubAppInstallResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<CompleteGitHubAppInstallResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut status__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Status => {
                            if status__.is_some() {
                                return Err(serde::de::Error::duplicate_field("status"));
                            }
                            status__ = map_.next_value()?;
                        }
                    }
                }
                Ok(CompleteGitHubAppInstallResponse {
                    status: status__,
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.CompleteGitHubAppInstallResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ComputeTarget {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.kind.is_some() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.ComputeTarget", len)?;
        if let Some(v) = self.kind.as_ref() {
            match v {
                compute_target::Kind::WorkerId(v) => {
                    struct_ser.serialize_field("workerId", v)?;
                }
                compute_target::Kind::LabelSelector(v) => {
                    struct_ser.serialize_field("labelSelector", v)?;
                }
                compute_target::Kind::K8sEnvTemplateId(v) => {
                    struct_ser.serialize_field("k8sEnvTemplateId", v)?;
                }
            }
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ComputeTarget {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "worker_id",
            "workerId",
            "label_selector",
            "labelSelector",
            "k8s_env_template_id",
            "k8sEnvTemplateId",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            WorkerId,
            LabelSelector,
            K8sEnvTemplateId,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "workerId" | "worker_id" => Ok(GeneratedField::WorkerId),
                            "labelSelector" | "label_selector" => Ok(GeneratedField::LabelSelector),
                            "k8sEnvTemplateId" | "k8s_env_template_id" => Ok(GeneratedField::K8sEnvTemplateId),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ComputeTarget;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ComputeTarget")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ComputeTarget, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut kind__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::WorkerId => {
                            if kind__.is_some() {
                                return Err(serde::de::Error::duplicate_field("workerId"));
                            }
                            kind__ = map_.next_value::<::std::option::Option<_>>()?.map(compute_target::Kind::WorkerId);
                        }
                        GeneratedField::LabelSelector => {
                            if kind__.is_some() {
                                return Err(serde::de::Error::duplicate_field("labelSelector"));
                            }
                            kind__ = map_.next_value::<::std::option::Option<_>>()?.map(compute_target::Kind::LabelSelector);
                        }
                        GeneratedField::K8sEnvTemplateId => {
                            if kind__.is_some() {
                                return Err(serde::de::Error::duplicate_field("k8sEnvTemplateId"));
                            }
                            kind__ = map_.next_value::<::std::option::Option<_>>()?.map(compute_target::Kind::K8sEnvTemplateId);
                        }
                    }
                }
                Ok(ComputeTarget {
                    kind: kind__,
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ComputeTarget", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ConfigureGitHubAppRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.app_id.is_empty() {
            len += 1;
        }
        if self.private_key_pem.is_some() {
            len += 1;
        }
        if !self.app_slug.is_empty() {
            len += 1;
        }
        if !self.installation_id.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.ConfigureGitHubAppRequest", len)?;
        if !self.app_id.is_empty() {
            struct_ser.serialize_field("appId", &self.app_id)?;
        }
        if let Some(v) = self.private_key_pem.as_ref() {
            struct_ser.serialize_field("privateKeyPem", v)?;
        }
        if !self.app_slug.is_empty() {
            struct_ser.serialize_field("appSlug", &self.app_slug)?;
        }
        if !self.installation_id.is_empty() {
            struct_ser.serialize_field("installationId", &self.installation_id)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ConfigureGitHubAppRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "app_id",
            "appId",
            "private_key_pem",
            "privateKeyPem",
            "app_slug",
            "appSlug",
            "installation_id",
            "installationId",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            AppId,
            PrivateKeyPem,
            AppSlug,
            InstallationId,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "appId" | "app_id" => Ok(GeneratedField::AppId),
                            "privateKeyPem" | "private_key_pem" => Ok(GeneratedField::PrivateKeyPem),
                            "appSlug" | "app_slug" => Ok(GeneratedField::AppSlug),
                            "installationId" | "installation_id" => Ok(GeneratedField::InstallationId),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ConfigureGitHubAppRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ConfigureGitHubAppRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ConfigureGitHubAppRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut app_id__ = None;
                let mut private_key_pem__ = None;
                let mut app_slug__ = None;
                let mut installation_id__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::AppId => {
                            if app_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("appId"));
                            }
                            app_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::PrivateKeyPem => {
                            if private_key_pem__.is_some() {
                                return Err(serde::de::Error::duplicate_field("privateKeyPem"));
                            }
                            private_key_pem__ = map_.next_value()?;
                        }
                        GeneratedField::AppSlug => {
                            if app_slug__.is_some() {
                                return Err(serde::de::Error::duplicate_field("appSlug"));
                            }
                            app_slug__ = Some(map_.next_value()?);
                        }
                        GeneratedField::InstallationId => {
                            if installation_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("installationId"));
                            }
                            installation_id__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(ConfigureGitHubAppRequest {
                    app_id: app_id__.unwrap_or_default(),
                    private_key_pem: private_key_pem__,
                    app_slug: app_slug__.unwrap_or_default(),
                    installation_id: installation_id__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ConfigureGitHubAppRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ConfigureGitHubAppResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.status.is_some() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.ConfigureGitHubAppResponse", len)?;
        if let Some(v) = self.status.as_ref() {
            struct_ser.serialize_field("status", v)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ConfigureGitHubAppResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "status",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Status,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "status" => Ok(GeneratedField::Status),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ConfigureGitHubAppResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ConfigureGitHubAppResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ConfigureGitHubAppResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut status__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Status => {
                            if status__.is_some() {
                                return Err(serde::de::Error::duplicate_field("status"));
                            }
                            status__ = map_.next_value()?;
                        }
                    }
                }
                Ok(ConfigureGitHubAppResponse {
                    status: status__,
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ConfigureGitHubAppResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ContentBlock {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.kind.is_some() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.ContentBlock", len)?;
        if let Some(v) = self.kind.as_ref() {
            match v {
                content_block::Kind::Text(v) => {
                    struct_ser.serialize_field("text", v)?;
                }
                content_block::Kind::Thinking(v) => {
                    struct_ser.serialize_field("thinking", v)?;
                }
                content_block::Kind::Reasoning(v) => {
                    struct_ser.serialize_field("reasoning", v)?;
                }
                content_block::Kind::ToolUse(v) => {
                    struct_ser.serialize_field("toolUse", v)?;
                }
                content_block::Kind::ToolResult(v) => {
                    struct_ser.serialize_field("toolResult", v)?;
                }
                content_block::Kind::Image(v) => {
                    struct_ser.serialize_field("image", v)?;
                }
            }
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ContentBlock {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "text",
            "thinking",
            "reasoning",
            "tool_use",
            "toolUse",
            "tool_result",
            "toolResult",
            "image",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Text,
            Thinking,
            Reasoning,
            ToolUse,
            ToolResult,
            Image,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "text" => Ok(GeneratedField::Text),
                            "thinking" => Ok(GeneratedField::Thinking),
                            "reasoning" => Ok(GeneratedField::Reasoning),
                            "toolUse" | "tool_use" => Ok(GeneratedField::ToolUse),
                            "toolResult" | "tool_result" => Ok(GeneratedField::ToolResult),
                            "image" => Ok(GeneratedField::Image),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ContentBlock;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ContentBlock")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ContentBlock, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut kind__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Text => {
                            if kind__.is_some() {
                                return Err(serde::de::Error::duplicate_field("text"));
                            }
                            kind__ = map_.next_value::<::std::option::Option<_>>()?.map(content_block::Kind::Text);
                        }
                        GeneratedField::Thinking => {
                            if kind__.is_some() {
                                return Err(serde::de::Error::duplicate_field("thinking"));
                            }
                            kind__ = map_.next_value::<::std::option::Option<_>>()?.map(content_block::Kind::Thinking);
                        }
                        GeneratedField::Reasoning => {
                            if kind__.is_some() {
                                return Err(serde::de::Error::duplicate_field("reasoning"));
                            }
                            kind__ = map_.next_value::<::std::option::Option<_>>()?.map(content_block::Kind::Reasoning)
;
                        }
                        GeneratedField::ToolUse => {
                            if kind__.is_some() {
                                return Err(serde::de::Error::duplicate_field("toolUse"));
                            }
                            kind__ = map_.next_value::<::std::option::Option<_>>()?.map(content_block::Kind::ToolUse)
;
                        }
                        GeneratedField::ToolResult => {
                            if kind__.is_some() {
                                return Err(serde::de::Error::duplicate_field("toolResult"));
                            }
                            kind__ = map_.next_value::<::std::option::Option<_>>()?.map(content_block::Kind::ToolResult)
;
                        }
                        GeneratedField::Image => {
                            if kind__.is_some() {
                                return Err(serde::de::Error::duplicate_field("image"));
                            }
                            kind__ = map_.next_value::<::std::option::Option<_>>()?.map(content_block::Kind::Image)
;
                        }
                    }
                }
                Ok(ContentBlock {
                    kind: kind__,
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ContentBlock", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ControlToWorkerFrame {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.control_seq != 0 {
            len += 1;
        }
        if self.frame.is_some() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.ControlToWorkerFrame", len)?;
        if self.control_seq != 0 {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("controlSeq", ToString::to_string(&self.control_seq).as_str())?;
        }
        if let Some(v) = self.frame.as_ref() {
            match v {
                control_to_worker_frame::Frame::Welcome(v) => {
                    struct_ser.serialize_field("welcome", v)?;
                }
                control_to_worker_frame::Frame::DispatchRun(v) => {
                    struct_ser.serialize_field("dispatchRun", v)?;
                }
                control_to_worker_frame::Frame::ResolveInterrupt(v) => {
                    struct_ser.serialize_field("resolveInterrupt", v)?;
                }
                control_to_worker_frame::Frame::CancelRunId(v) => {
                    struct_ser.serialize_field("cancelRunId", v)?;
                }
                control_to_worker_frame::Frame::AckEventSeq(v) => {
                    #[allow(clippy::needless_borrow)]
                    #[allow(clippy::needless_borrows_for_generic_args)]
                    struct_ser.serialize_field("ackEventSeq", ToString::to_string(&v).as_str())?;
                }
                control_to_worker_frame::Frame::UpdateWorker(v) => {
                    struct_ser.serialize_field("updateWorker", v)?;
                }
                control_to_worker_frame::Frame::RunAck(v) => {
                    struct_ser.serialize_field("runAck", v)?;
                }
            }
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ControlToWorkerFrame {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "control_seq",
            "controlSeq",
            "welcome",
            "dispatch_run",
            "dispatchRun",
            "resolve_interrupt",
            "resolveInterrupt",
            "cancel_run_id",
            "cancelRunId",
            "ack_event_seq",
            "ackEventSeq",
            "update_worker",
            "updateWorker",
            "run_ack",
            "runAck",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            ControlSeq,
            Welcome,
            DispatchRun,
            ResolveInterrupt,
            CancelRunId,
            AckEventSeq,
            UpdateWorker,
            RunAck,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "controlSeq" | "control_seq" => Ok(GeneratedField::ControlSeq),
                            "welcome" => Ok(GeneratedField::Welcome),
                            "dispatchRun" | "dispatch_run" => Ok(GeneratedField::DispatchRun),
                            "resolveInterrupt" | "resolve_interrupt" => Ok(GeneratedField::ResolveInterrupt),
                            "cancelRunId" | "cancel_run_id" => Ok(GeneratedField::CancelRunId),
                            "ackEventSeq" | "ack_event_seq" => Ok(GeneratedField::AckEventSeq),
                            "updateWorker" | "update_worker" => Ok(GeneratedField::UpdateWorker),
                            "runAck" | "run_ack" => Ok(GeneratedField::RunAck),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ControlToWorkerFrame;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ControlToWorkerFrame")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ControlToWorkerFrame, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut control_seq__ = None;
                let mut frame__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::ControlSeq => {
                            if control_seq__.is_some() {
                                return Err(serde::de::Error::duplicate_field("controlSeq"));
                            }
                            control_seq__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::Welcome => {
                            if frame__.is_some() {
                                return Err(serde::de::Error::duplicate_field("welcome"));
                            }
                            frame__ = map_.next_value::<::std::option::Option<_>>()?.map(control_to_worker_frame::Frame::Welcome)
;
                        }
                        GeneratedField::DispatchRun => {
                            if frame__.is_some() {
                                return Err(serde::de::Error::duplicate_field("dispatchRun"));
                            }
                            frame__ = map_.next_value::<::std::option::Option<_>>()?.map(control_to_worker_frame::Frame::DispatchRun)
;
                        }
                        GeneratedField::ResolveInterrupt => {
                            if frame__.is_some() {
                                return Err(serde::de::Error::duplicate_field("resolveInterrupt"));
                            }
                            frame__ = map_.next_value::<::std::option::Option<_>>()?.map(control_to_worker_frame::Frame::ResolveInterrupt)
;
                        }
                        GeneratedField::CancelRunId => {
                            if frame__.is_some() {
                                return Err(serde::de::Error::duplicate_field("cancelRunId"));
                            }
                            frame__ = map_.next_value::<::std::option::Option<_>>()?.map(control_to_worker_frame::Frame::CancelRunId);
                        }
                        GeneratedField::AckEventSeq => {
                            if frame__.is_some() {
                                return Err(serde::de::Error::duplicate_field("ackEventSeq"));
                            }
                            frame__ = map_.next_value::<::std::option::Option<::pbjson::private::NumberDeserialize<_>>>()?.map(|x| control_to_worker_frame::Frame::AckEventSeq(x.0));
                        }
                        GeneratedField::UpdateWorker => {
                            if frame__.is_some() {
                                return Err(serde::de::Error::duplicate_field("updateWorker"));
                            }
                            frame__ = map_.next_value::<::std::option::Option<_>>()?.map(control_to_worker_frame::Frame::UpdateWorker)
;
                        }
                        GeneratedField::RunAck => {
                            if frame__.is_some() {
                                return Err(serde::de::Error::duplicate_field("runAck"));
                            }
                            frame__ = map_.next_value::<::std::option::Option<_>>()?.map(control_to_worker_frame::Frame::RunAck)
;
                        }
                    }
                }
                Ok(ControlToWorkerFrame {
                    control_seq: control_seq__.unwrap_or_default(),
                    frame: frame__,
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ControlToWorkerFrame", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for CreateSessionRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.project_id.is_empty() {
            len += 1;
        }
        if !self.title.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.CreateSessionRequest", len)?;
        if !self.project_id.is_empty() {
            struct_ser.serialize_field("projectId", &self.project_id)?;
        }
        if !self.title.is_empty() {
            struct_ser.serialize_field("title", &self.title)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for CreateSessionRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "project_id",
            "projectId",
            "title",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            ProjectId,
            Title,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "projectId" | "project_id" => Ok(GeneratedField::ProjectId),
                            "title" => Ok(GeneratedField::Title),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = CreateSessionRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.CreateSessionRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<CreateSessionRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut project_id__ = None;
                let mut title__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::ProjectId => {
                            if project_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("projectId"));
                            }
                            project_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Title => {
                            if title__.is_some() {
                                return Err(serde::de::Error::duplicate_field("title"));
                            }
                            title__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(CreateSessionRequest {
                    project_id: project_id__.unwrap_or_default(),
                    title: title__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.CreateSessionRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for CreateSessionResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.session.is_some() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.CreateSessionResponse", len)?;
        if let Some(v) = self.session.as_ref() {
            struct_ser.serialize_field("session", v)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for CreateSessionResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "session",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Session,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "session" => Ok(GeneratedField::Session),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = CreateSessionResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.CreateSessionResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<CreateSessionResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut session__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Session => {
                            if session__.is_some() {
                                return Err(serde::de::Error::duplicate_field("session"));
                            }
                            session__ = map_.next_value()?;
                        }
                    }
                }
                Ok(CreateSessionResponse {
                    session: session__,
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.CreateSessionResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for DeleteEnvTemplateRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.template_id.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.DeleteEnvTemplateRequest", len)?;
        if !self.template_id.is_empty() {
            struct_ser.serialize_field("templateId", &self.template_id)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for DeleteEnvTemplateRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "template_id",
            "templateId",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            TemplateId,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "templateId" | "template_id" => Ok(GeneratedField::TemplateId),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = DeleteEnvTemplateRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.DeleteEnvTemplateRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<DeleteEnvTemplateRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut template_id__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::TemplateId => {
                            if template_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("templateId"));
                            }
                            template_id__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(DeleteEnvTemplateRequest {
                    template_id: template_id__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.DeleteEnvTemplateRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for DeleteEnvTemplateResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.ok {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.DeleteEnvTemplateResponse", len)?;
        if self.ok {
            struct_ser.serialize_field("ok", &self.ok)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for DeleteEnvTemplateResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "ok",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Ok,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "ok" => Ok(GeneratedField::Ok),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = DeleteEnvTemplateResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.DeleteEnvTemplateResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<DeleteEnvTemplateResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut ok__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Ok => {
                            if ok__.is_some() {
                                return Err(serde::de::Error::duplicate_field("ok"));
                            }
                            ok__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(DeleteEnvTemplateResponse {
                    ok: ok__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.DeleteEnvTemplateResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for DeleteK8sClusterRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.cluster_id.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.DeleteK8sClusterRequest", len)?;
        if !self.cluster_id.is_empty() {
            struct_ser.serialize_field("clusterId", &self.cluster_id)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for DeleteK8sClusterRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "cluster_id",
            "clusterId",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            ClusterId,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "clusterId" | "cluster_id" => Ok(GeneratedField::ClusterId),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = DeleteK8sClusterRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.DeleteK8sClusterRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<DeleteK8sClusterRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut cluster_id__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::ClusterId => {
                            if cluster_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("clusterId"));
                            }
                            cluster_id__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(DeleteK8sClusterRequest {
                    cluster_id: cluster_id__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.DeleteK8sClusterRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for DeleteK8sClusterResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.ok {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.DeleteK8sClusterResponse", len)?;
        if self.ok {
            struct_ser.serialize_field("ok", &self.ok)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for DeleteK8sClusterResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "ok",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Ok,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "ok" => Ok(GeneratedField::Ok),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = DeleteK8sClusterResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.DeleteK8sClusterResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<DeleteK8sClusterResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut ok__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Ok => {
                            if ok__.is_some() {
                                return Err(serde::de::Error::duplicate_field("ok"));
                            }
                            ok__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(DeleteK8sClusterResponse {
                    ok: ok__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.DeleteK8sClusterResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for DeleteMcpServerRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.mcp_id.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.DeleteMcpServerRequest", len)?;
        if !self.mcp_id.is_empty() {
            struct_ser.serialize_field("mcpId", &self.mcp_id)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for DeleteMcpServerRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "mcp_id",
            "mcpId",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            McpId,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "mcpId" | "mcp_id" => Ok(GeneratedField::McpId),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = DeleteMcpServerRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.DeleteMcpServerRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<DeleteMcpServerRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut mcp_id__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::McpId => {
                            if mcp_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("mcpId"));
                            }
                            mcp_id__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(DeleteMcpServerRequest {
                    mcp_id: mcp_id__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.DeleteMcpServerRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for DeleteMcpServerResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.ok {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.DeleteMcpServerResponse", len)?;
        if self.ok {
            struct_ser.serialize_field("ok", &self.ok)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for DeleteMcpServerResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "ok",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Ok,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "ok" => Ok(GeneratedField::Ok),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = DeleteMcpServerResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.DeleteMcpServerResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<DeleteMcpServerResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut ok__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Ok => {
                            if ok__.is_some() {
                                return Err(serde::de::Error::duplicate_field("ok"));
                            }
                            ok__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(DeleteMcpServerResponse {
                    ok: ok__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.DeleteMcpServerResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for DeleteMemoryRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.project_id.is_empty() {
            len += 1;
        }
        if !self.slug.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.DeleteMemoryRequest", len)?;
        if !self.project_id.is_empty() {
            struct_ser.serialize_field("projectId", &self.project_id)?;
        }
        if !self.slug.is_empty() {
            struct_ser.serialize_field("slug", &self.slug)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for DeleteMemoryRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "project_id",
            "projectId",
            "slug",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            ProjectId,
            Slug,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "projectId" | "project_id" => Ok(GeneratedField::ProjectId),
                            "slug" => Ok(GeneratedField::Slug),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = DeleteMemoryRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.DeleteMemoryRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<DeleteMemoryRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut project_id__ = None;
                let mut slug__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::ProjectId => {
                            if project_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("projectId"));
                            }
                            project_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Slug => {
                            if slug__.is_some() {
                                return Err(serde::de::Error::duplicate_field("slug"));
                            }
                            slug__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(DeleteMemoryRequest {
                    project_id: project_id__.unwrap_or_default(),
                    slug: slug__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.DeleteMemoryRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for DeleteMemoryResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.ok {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.DeleteMemoryResponse", len)?;
        if self.ok {
            struct_ser.serialize_field("ok", &self.ok)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for DeleteMemoryResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "ok",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Ok,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "ok" => Ok(GeneratedField::Ok),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = DeleteMemoryResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.DeleteMemoryResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<DeleteMemoryResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut ok__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Ok => {
                            if ok__.is_some() {
                                return Err(serde::de::Error::duplicate_field("ok"));
                            }
                            ok__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(DeleteMemoryResponse {
                    ok: ok__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.DeleteMemoryResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for DeleteModelProfileRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.profile_id.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.DeleteModelProfileRequest", len)?;
        if !self.profile_id.is_empty() {
            struct_ser.serialize_field("profileId", &self.profile_id)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for DeleteModelProfileRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "profile_id",
            "profileId",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            ProfileId,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "profileId" | "profile_id" => Ok(GeneratedField::ProfileId),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = DeleteModelProfileRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.DeleteModelProfileRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<DeleteModelProfileRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut profile_id__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::ProfileId => {
                            if profile_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("profileId"));
                            }
                            profile_id__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(DeleteModelProfileRequest {
                    profile_id: profile_id__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.DeleteModelProfileRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for DeleteModelProfileResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.ok {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.DeleteModelProfileResponse", len)?;
        if self.ok {
            struct_ser.serialize_field("ok", &self.ok)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for DeleteModelProfileResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "ok",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Ok,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "ok" => Ok(GeneratedField::Ok),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = DeleteModelProfileResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.DeleteModelProfileResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<DeleteModelProfileResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut ok__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Ok => {
                            if ok__.is_some() {
                                return Err(serde::de::Error::duplicate_field("ok"));
                            }
                            ok__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(DeleteModelProfileResponse {
                    ok: ok__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.DeleteModelProfileResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for DeleteProjectRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.project_id.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.DeleteProjectRequest", len)?;
        if !self.project_id.is_empty() {
            struct_ser.serialize_field("projectId", &self.project_id)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for DeleteProjectRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "project_id",
            "projectId",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            ProjectId,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "projectId" | "project_id" => Ok(GeneratedField::ProjectId),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = DeleteProjectRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.DeleteProjectRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<DeleteProjectRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut project_id__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::ProjectId => {
                            if project_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("projectId"));
                            }
                            project_id__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(DeleteProjectRequest {
                    project_id: project_id__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.DeleteProjectRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for DeleteProjectResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.ok {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.DeleteProjectResponse", len)?;
        if self.ok {
            struct_ser.serialize_field("ok", &self.ok)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for DeleteProjectResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "ok",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Ok,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "ok" => Ok(GeneratedField::Ok),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = DeleteProjectResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.DeleteProjectResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<DeleteProjectResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut ok__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Ok => {
                            if ok__.is_some() {
                                return Err(serde::de::Error::duplicate_field("ok"));
                            }
                            ok__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(DeleteProjectResponse {
                    ok: ok__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.DeleteProjectResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for DeleteSessionRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.session_id.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.DeleteSessionRequest", len)?;
        if !self.session_id.is_empty() {
            struct_ser.serialize_field("sessionId", &self.session_id)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for DeleteSessionRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "session_id",
            "sessionId",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            SessionId,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "sessionId" | "session_id" => Ok(GeneratedField::SessionId),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = DeleteSessionRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.DeleteSessionRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<DeleteSessionRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut session_id__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::SessionId => {
                            if session_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("sessionId"));
                            }
                            session_id__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(DeleteSessionRequest {
                    session_id: session_id__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.DeleteSessionRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for DeleteSessionResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.ok {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.DeleteSessionResponse", len)?;
        if self.ok {
            struct_ser.serialize_field("ok", &self.ok)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for DeleteSessionResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "ok",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Ok,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "ok" => Ok(GeneratedField::Ok),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = DeleteSessionResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.DeleteSessionResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<DeleteSessionResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut ok__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Ok => {
                            if ok__.is_some() {
                                return Err(serde::de::Error::duplicate_field("ok"));
                            }
                            ok__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(DeleteSessionResponse {
                    ok: ok__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.DeleteSessionResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for DeleteSkillRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.skill_id.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.DeleteSkillRequest", len)?;
        if !self.skill_id.is_empty() {
            struct_ser.serialize_field("skillId", &self.skill_id)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for DeleteSkillRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "skill_id",
            "skillId",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            SkillId,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "skillId" | "skill_id" => Ok(GeneratedField::SkillId),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = DeleteSkillRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.DeleteSkillRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<DeleteSkillRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut skill_id__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::SkillId => {
                            if skill_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("skillId"));
                            }
                            skill_id__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(DeleteSkillRequest {
                    skill_id: skill_id__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.DeleteSkillRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for DeleteSkillResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.ok {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.DeleteSkillResponse", len)?;
        if self.ok {
            struct_ser.serialize_field("ok", &self.ok)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for DeleteSkillResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "ok",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Ok,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "ok" => Ok(GeneratedField::Ok),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = DeleteSkillResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.DeleteSkillResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<DeleteSkillResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut ok__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Ok => {
                            if ok__.is_some() {
                                return Err(serde::de::Error::duplicate_field("ok"));
                            }
                            ok__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(DeleteSkillResponse {
                    ok: ok__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.DeleteSkillResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for DeleteSshHostRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.ssh_host_id.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.DeleteSshHostRequest", len)?;
        if !self.ssh_host_id.is_empty() {
            struct_ser.serialize_field("sshHostId", &self.ssh_host_id)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for DeleteSshHostRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "ssh_host_id",
            "sshHostId",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            SshHostId,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "sshHostId" | "ssh_host_id" => Ok(GeneratedField::SshHostId),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = DeleteSshHostRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.DeleteSshHostRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<DeleteSshHostRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut ssh_host_id__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::SshHostId => {
                            if ssh_host_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("sshHostId"));
                            }
                            ssh_host_id__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(DeleteSshHostRequest {
                    ssh_host_id: ssh_host_id__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.DeleteSshHostRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for DeleteSshHostResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.ok {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.DeleteSshHostResponse", len)?;
        if self.ok {
            struct_ser.serialize_field("ok", &self.ok)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for DeleteSshHostResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "ok",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Ok,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "ok" => Ok(GeneratedField::Ok),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = DeleteSshHostResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.DeleteSshHostResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<DeleteSshHostResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut ok__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Ok => {
                            if ok__.is_some() {
                                return Err(serde::de::Error::duplicate_field("ok"));
                            }
                            ok__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(DeleteSshHostResponse {
                    ok: ok__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.DeleteSshHostResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for DeploySshWorkerRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.ssh_host_id.is_empty() {
            len += 1;
        }
        if !self.control_public_url.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.DeploySshWorkerRequest", len)?;
        if !self.ssh_host_id.is_empty() {
            struct_ser.serialize_field("sshHostId", &self.ssh_host_id)?;
        }
        if !self.control_public_url.is_empty() {
            struct_ser.serialize_field("controlPublicUrl", &self.control_public_url)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for DeploySshWorkerRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "ssh_host_id",
            "sshHostId",
            "control_public_url",
            "controlPublicUrl",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            SshHostId,
            ControlPublicUrl,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "sshHostId" | "ssh_host_id" => Ok(GeneratedField::SshHostId),
                            "controlPublicUrl" | "control_public_url" => Ok(GeneratedField::ControlPublicUrl),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = DeploySshWorkerRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.DeploySshWorkerRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<DeploySshWorkerRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut ssh_host_id__ = None;
                let mut control_public_url__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::SshHostId => {
                            if ssh_host_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("sshHostId"));
                            }
                            ssh_host_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::ControlPublicUrl => {
                            if control_public_url__.is_some() {
                                return Err(serde::de::Error::duplicate_field("controlPublicUrl"));
                            }
                            control_public_url__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(DeploySshWorkerRequest {
                    ssh_host_id: ssh_host_id__.unwrap_or_default(),
                    control_public_url: control_public_url__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.DeploySshWorkerRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for DeploySshWorkerResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.host.is_some() {
            len += 1;
        }
        if !self.deploy_log.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.DeploySshWorkerResponse", len)?;
        if let Some(v) = self.host.as_ref() {
            struct_ser.serialize_field("host", v)?;
        }
        if !self.deploy_log.is_empty() {
            struct_ser.serialize_field("deployLog", &self.deploy_log)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for DeploySshWorkerResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "host",
            "deploy_log",
            "deployLog",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Host,
            DeployLog,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "host" => Ok(GeneratedField::Host),
                            "deployLog" | "deploy_log" => Ok(GeneratedField::DeployLog),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = DeploySshWorkerResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.DeploySshWorkerResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<DeploySshWorkerResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut host__ = None;
                let mut deploy_log__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Host => {
                            if host__.is_some() {
                                return Err(serde::de::Error::duplicate_field("host"));
                            }
                            host__ = map_.next_value()?;
                        }
                        GeneratedField::DeployLog => {
                            if deploy_log__.is_some() {
                                return Err(serde::de::Error::duplicate_field("deployLog"));
                            }
                            deploy_log__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(DeploySshWorkerResponse {
                    host: host__,
                    deploy_log: deploy_log__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.DeploySshWorkerResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for DisconnectGitHubAppRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let len = 0;
        let struct_ser = serializer.serialize_struct("harness.v1.DisconnectGitHubAppRequest", len)?;
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for DisconnectGitHubAppRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                            Err(serde::de::Error::unknown_field(value, FIELDS))
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = DisconnectGitHubAppRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.DisconnectGitHubAppRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<DisconnectGitHubAppRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                while map_.next_key::<GeneratedField>()?.is_some() {
                    let _ = map_.next_value::<serde::de::IgnoredAny>()?;
                }
                Ok(DisconnectGitHubAppRequest {
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.DisconnectGitHubAppRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for DisconnectGitHubAppResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.ok {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.DisconnectGitHubAppResponse", len)?;
        if self.ok {
            struct_ser.serialize_field("ok", &self.ok)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for DisconnectGitHubAppResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "ok",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Ok,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "ok" => Ok(GeneratedField::Ok),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = DisconnectGitHubAppResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.DisconnectGitHubAppResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<DisconnectGitHubAppResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut ok__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Ok => {
                            if ok__.is_some() {
                                return Err(serde::de::Error::duplicate_field("ok"));
                            }
                            ok__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(DisconnectGitHubAppResponse {
                    ok: ok__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.DisconnectGitHubAppResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for EncryptedReasoning {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.id.is_empty() {
            len += 1;
        }
        if !self.summary.is_empty() {
            len += 1;
        }
        if !self.encrypted_content.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.EncryptedReasoning", len)?;
        if !self.id.is_empty() {
            struct_ser.serialize_field("id", &self.id)?;
        }
        if !self.summary.is_empty() {
            struct_ser.serialize_field("summary", &self.summary)?;
        }
        if !self.encrypted_content.is_empty() {
            struct_ser.serialize_field("encryptedContent", &self.encrypted_content)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for EncryptedReasoning {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "id",
            "summary",
            "encrypted_content",
            "encryptedContent",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Id,
            Summary,
            EncryptedContent,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "id" => Ok(GeneratedField::Id),
                            "summary" => Ok(GeneratedField::Summary),
                            "encryptedContent" | "encrypted_content" => Ok(GeneratedField::EncryptedContent),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = EncryptedReasoning;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.EncryptedReasoning")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<EncryptedReasoning, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut id__ = None;
                let mut summary__ = None;
                let mut encrypted_content__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Id => {
                            if id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("id"));
                            }
                            id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Summary => {
                            if summary__.is_some() {
                                return Err(serde::de::Error::duplicate_field("summary"));
                            }
                            summary__ = Some(map_.next_value()?);
                        }
                        GeneratedField::EncryptedContent => {
                            if encrypted_content__.is_some() {
                                return Err(serde::de::Error::duplicate_field("encryptedContent"));
                            }
                            encrypted_content__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(EncryptedReasoning {
                    id: id__.unwrap_or_default(),
                    summary: summary__.unwrap_or_default(),
                    encrypted_content: encrypted_content__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.EncryptedReasoning", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for EndpointMode {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let variant = match self {
            Self::Unspecified => "ENDPOINT_MODE_UNSPECIFIED",
            Self::ControlPlane => "ENDPOINT_MODE_CONTROL_PLANE",
        };
        serializer.serialize_str(variant)
    }
}
impl<'de> serde::Deserialize<'de> for EndpointMode {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "ENDPOINT_MODE_UNSPECIFIED",
            "ENDPOINT_MODE_CONTROL_PLANE",
        ];

        struct GeneratedVisitor;

        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = EndpointMode;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(formatter, "expected one of: {:?}", &FIELDS)
            }

            fn visit_i64<E>(self, v: i64) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                i32::try_from(v)
                    .ok()
                    .and_then(|x| x.try_into().ok())
                    .ok_or_else(|| {
                        serde::de::Error::invalid_value(serde::de::Unexpected::Signed(v), &self)
                    })
            }

            fn visit_u64<E>(self, v: u64) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                i32::try_from(v)
                    .ok()
                    .and_then(|x| x.try_into().ok())
                    .ok_or_else(|| {
                        serde::de::Error::invalid_value(serde::de::Unexpected::Unsigned(v), &self)
                    })
            }

            fn visit_str<E>(self, value: &str) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                match value {
                    "ENDPOINT_MODE_UNSPECIFIED" => Ok(EndpointMode::Unspecified),
                    "ENDPOINT_MODE_CONTROL_PLANE" => Ok(EndpointMode::ControlPlane),
                    _ => Err(serde::de::Error::unknown_variant(value, FIELDS)),
                }
            }
        }
        deserializer.deserialize_any(GeneratedVisitor)
    }
}
impl serde::Serialize for EnvTemplate {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.id.is_empty() {
            len += 1;
        }
        if !self.cluster_id.is_empty() {
            len += 1;
        }
        if !self.name.is_empty() {
            len += 1;
        }
        if !self.description.is_empty() {
            len += 1;
        }
        if !self.dockerfile_content.is_empty() {
            len += 1;
        }
        if !self.last_built_hash.is_empty() {
            len += 1;
        }
        if !self.last_image_ref.is_empty() {
            len += 1;
        }
        if self.updated_at_unix_ms != 0 {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.EnvTemplate", len)?;
        if !self.id.is_empty() {
            struct_ser.serialize_field("id", &self.id)?;
        }
        if !self.cluster_id.is_empty() {
            struct_ser.serialize_field("clusterId", &self.cluster_id)?;
        }
        if !self.name.is_empty() {
            struct_ser.serialize_field("name", &self.name)?;
        }
        if !self.description.is_empty() {
            struct_ser.serialize_field("description", &self.description)?;
        }
        if !self.dockerfile_content.is_empty() {
            struct_ser.serialize_field("dockerfileContent", &self.dockerfile_content)?;
        }
        if !self.last_built_hash.is_empty() {
            struct_ser.serialize_field("lastBuiltHash", &self.last_built_hash)?;
        }
        if !self.last_image_ref.is_empty() {
            struct_ser.serialize_field("lastImageRef", &self.last_image_ref)?;
        }
        if self.updated_at_unix_ms != 0 {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("updatedAtUnixMs", ToString::to_string(&self.updated_at_unix_ms).as_str())?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for EnvTemplate {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "id",
            "cluster_id",
            "clusterId",
            "name",
            "description",
            "dockerfile_content",
            "dockerfileContent",
            "last_built_hash",
            "lastBuiltHash",
            "last_image_ref",
            "lastImageRef",
            "updated_at_unix_ms",
            "updatedAtUnixMs",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Id,
            ClusterId,
            Name,
            Description,
            DockerfileContent,
            LastBuiltHash,
            LastImageRef,
            UpdatedAtUnixMs,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "id" => Ok(GeneratedField::Id),
                            "clusterId" | "cluster_id" => Ok(GeneratedField::ClusterId),
                            "name" => Ok(GeneratedField::Name),
                            "description" => Ok(GeneratedField::Description),
                            "dockerfileContent" | "dockerfile_content" => Ok(GeneratedField::DockerfileContent),
                            "lastBuiltHash" | "last_built_hash" => Ok(GeneratedField::LastBuiltHash),
                            "lastImageRef" | "last_image_ref" => Ok(GeneratedField::LastImageRef),
                            "updatedAtUnixMs" | "updated_at_unix_ms" => Ok(GeneratedField::UpdatedAtUnixMs),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = EnvTemplate;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.EnvTemplate")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<EnvTemplate, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut id__ = None;
                let mut cluster_id__ = None;
                let mut name__ = None;
                let mut description__ = None;
                let mut dockerfile_content__ = None;
                let mut last_built_hash__ = None;
                let mut last_image_ref__ = None;
                let mut updated_at_unix_ms__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Id => {
                            if id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("id"));
                            }
                            id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::ClusterId => {
                            if cluster_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("clusterId"));
                            }
                            cluster_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Name => {
                            if name__.is_some() {
                                return Err(serde::de::Error::duplicate_field("name"));
                            }
                            name__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Description => {
                            if description__.is_some() {
                                return Err(serde::de::Error::duplicate_field("description"));
                            }
                            description__ = Some(map_.next_value()?);
                        }
                        GeneratedField::DockerfileContent => {
                            if dockerfile_content__.is_some() {
                                return Err(serde::de::Error::duplicate_field("dockerfileContent"));
                            }
                            dockerfile_content__ = Some(map_.next_value()?);
                        }
                        GeneratedField::LastBuiltHash => {
                            if last_built_hash__.is_some() {
                                return Err(serde::de::Error::duplicate_field("lastBuiltHash"));
                            }
                            last_built_hash__ = Some(map_.next_value()?);
                        }
                        GeneratedField::LastImageRef => {
                            if last_image_ref__.is_some() {
                                return Err(serde::de::Error::duplicate_field("lastImageRef"));
                            }
                            last_image_ref__ = Some(map_.next_value()?);
                        }
                        GeneratedField::UpdatedAtUnixMs => {
                            if updated_at_unix_ms__.is_some() {
                                return Err(serde::de::Error::duplicate_field("updatedAtUnixMs"));
                            }
                            updated_at_unix_ms__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                    }
                }
                Ok(EnvTemplate {
                    id: id__.unwrap_or_default(),
                    cluster_id: cluster_id__.unwrap_or_default(),
                    name: name__.unwrap_or_default(),
                    description: description__.unwrap_or_default(),
                    dockerfile_content: dockerfile_content__.unwrap_or_default(),
                    last_built_hash: last_built_hash__.unwrap_or_default(),
                    last_image_ref: last_image_ref__.unwrap_or_default(),
                    updated_at_unix_ms: updated_at_unix_ms__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.EnvTemplate", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ExecutionPolicy {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.permission_mode != 0 {
            len += 1;
        }
        if self.sandbox.is_some() {
            len += 1;
        }
        if !self.allowed_command_prefixes.is_empty() {
            len += 1;
        }
        if !self.denied_command_prefixes.is_empty() {
            len += 1;
        }
        if self.max_rounds != 0 {
            len += 1;
        }
        if self.interrupt_timeout_sec != 0 {
            len += 1;
        }
        if self.max_artifact_bytes != 0 {
            len += 1;
        }
        if !self.goal_condition.is_empty() {
            len += 1;
        }
        if self.checkpoints_enabled {
            len += 1;
        }
        if !self.hooks.is_empty() {
            len += 1;
        }
        if !self.custom_system_prompt.is_empty() {
            len += 1;
        }
        if self.plan_mode {
            len += 1;
        }
        if self.limit_turns.is_some() {
            len += 1;
        }
        if self.doom_loop_protection.is_some() {
            len += 1;
        }
        if self.background_max_turns != 0 {
            len += 1;
        }
        if self.subagent_max_turns != 0 {
            len += 1;
        }
        if self.subagent_timeout_seconds != 0 {
            len += 1;
        }
        if self.custom_context_limit {
            len += 1;
        }
        if self.context_char_limit != 0 {
            len += 1;
        }
        if self.context_soft_cap_tokens.is_some() {
            len += 1;
        }
        if self.auto_wake.is_some() {
            len += 1;
        }
        if self.headless_background {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.ExecutionPolicy", len)?;
        if self.permission_mode != 0 {
            let v = PermissionMode::try_from(self.permission_mode)
                .map_err(|_| serde::ser::Error::custom(format!("Invalid variant {}", self.permission_mode)))?;
            struct_ser.serialize_field("permissionMode", &v)?;
        }
        if let Some(v) = self.sandbox.as_ref() {
            struct_ser.serialize_field("sandbox", v)?;
        }
        if !self.allowed_command_prefixes.is_empty() {
            struct_ser.serialize_field("allowedCommandPrefixes", &self.allowed_command_prefixes)?;
        }
        if !self.denied_command_prefixes.is_empty() {
            struct_ser.serialize_field("deniedCommandPrefixes", &self.denied_command_prefixes)?;
        }
        if self.max_rounds != 0 {
            struct_ser.serialize_field("maxRounds", &self.max_rounds)?;
        }
        if self.interrupt_timeout_sec != 0 {
            struct_ser.serialize_field("interruptTimeoutSec", &self.interrupt_timeout_sec)?;
        }
        if self.max_artifact_bytes != 0 {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("maxArtifactBytes", ToString::to_string(&self.max_artifact_bytes).as_str())?;
        }
        if !self.goal_condition.is_empty() {
            struct_ser.serialize_field("goalCondition", &self.goal_condition)?;
        }
        if self.checkpoints_enabled {
            struct_ser.serialize_field("checkpointsEnabled", &self.checkpoints_enabled)?;
        }
        if !self.hooks.is_empty() {
            struct_ser.serialize_field("hooks", &self.hooks)?;
        }
        if !self.custom_system_prompt.is_empty() {
            struct_ser.serialize_field("customSystemPrompt", &self.custom_system_prompt)?;
        }
        if self.plan_mode {
            struct_ser.serialize_field("planMode", &self.plan_mode)?;
        }
        if let Some(v) = self.limit_turns.as_ref() {
            struct_ser.serialize_field("limitTurns", v)?;
        }
        if let Some(v) = self.doom_loop_protection.as_ref() {
            struct_ser.serialize_field("doomLoopProtection", v)?;
        }
        if self.background_max_turns != 0 {
            struct_ser.serialize_field("backgroundMaxTurns", &self.background_max_turns)?;
        }
        if self.subagent_max_turns != 0 {
            struct_ser.serialize_field("subagentMaxTurns", &self.subagent_max_turns)?;
        }
        if self.subagent_timeout_seconds != 0 {
            struct_ser.serialize_field("subagentTimeoutSeconds", &self.subagent_timeout_seconds)?;
        }
        if self.custom_context_limit {
            struct_ser.serialize_field("customContextLimit", &self.custom_context_limit)?;
        }
        if self.context_char_limit != 0 {
            struct_ser.serialize_field("contextCharLimit", &self.context_char_limit)?;
        }
        if let Some(v) = self.context_soft_cap_tokens.as_ref() {
            struct_ser.serialize_field("contextSoftCapTokens", v)?;
        }
        if let Some(v) = self.auto_wake.as_ref() {
            struct_ser.serialize_field("autoWake", v)?;
        }
        if self.headless_background {
            struct_ser.serialize_field("headlessBackground", &self.headless_background)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ExecutionPolicy {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "permission_mode",
            "permissionMode",
            "sandbox",
            "allowed_command_prefixes",
            "allowedCommandPrefixes",
            "denied_command_prefixes",
            "deniedCommandPrefixes",
            "max_rounds",
            "maxRounds",
            "interrupt_timeout_sec",
            "interruptTimeoutSec",
            "max_artifact_bytes",
            "maxArtifactBytes",
            "goal_condition",
            "goalCondition",
            "checkpoints_enabled",
            "checkpointsEnabled",
            "hooks",
            "custom_system_prompt",
            "customSystemPrompt",
            "plan_mode",
            "planMode",
            "limit_turns",
            "limitTurns",
            "doom_loop_protection",
            "doomLoopProtection",
            "background_max_turns",
            "backgroundMaxTurns",
            "subagent_max_turns",
            "subagentMaxTurns",
            "subagent_timeout_seconds",
            "subagentTimeoutSeconds",
            "custom_context_limit",
            "customContextLimit",
            "context_char_limit",
            "contextCharLimit",
            "context_soft_cap_tokens",
            "contextSoftCapTokens",
            "auto_wake",
            "autoWake",
            "headless_background",
            "headlessBackground",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            PermissionMode,
            Sandbox,
            AllowedCommandPrefixes,
            DeniedCommandPrefixes,
            MaxRounds,
            InterruptTimeoutSec,
            MaxArtifactBytes,
            GoalCondition,
            CheckpointsEnabled,
            Hooks,
            CustomSystemPrompt,
            PlanMode,
            LimitTurns,
            DoomLoopProtection,
            BackgroundMaxTurns,
            SubagentMaxTurns,
            SubagentTimeoutSeconds,
            CustomContextLimit,
            ContextCharLimit,
            ContextSoftCapTokens,
            AutoWake,
            HeadlessBackground,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "permissionMode" | "permission_mode" => Ok(GeneratedField::PermissionMode),
                            "sandbox" => Ok(GeneratedField::Sandbox),
                            "allowedCommandPrefixes" | "allowed_command_prefixes" => Ok(GeneratedField::AllowedCommandPrefixes),
                            "deniedCommandPrefixes" | "denied_command_prefixes" => Ok(GeneratedField::DeniedCommandPrefixes),
                            "maxRounds" | "max_rounds" => Ok(GeneratedField::MaxRounds),
                            "interruptTimeoutSec" | "interrupt_timeout_sec" => Ok(GeneratedField::InterruptTimeoutSec),
                            "maxArtifactBytes" | "max_artifact_bytes" => Ok(GeneratedField::MaxArtifactBytes),
                            "goalCondition" | "goal_condition" => Ok(GeneratedField::GoalCondition),
                            "checkpointsEnabled" | "checkpoints_enabled" => Ok(GeneratedField::CheckpointsEnabled),
                            "hooks" => Ok(GeneratedField::Hooks),
                            "customSystemPrompt" | "custom_system_prompt" => Ok(GeneratedField::CustomSystemPrompt),
                            "planMode" | "plan_mode" => Ok(GeneratedField::PlanMode),
                            "limitTurns" | "limit_turns" => Ok(GeneratedField::LimitTurns),
                            "doomLoopProtection" | "doom_loop_protection" => Ok(GeneratedField::DoomLoopProtection),
                            "backgroundMaxTurns" | "background_max_turns" => Ok(GeneratedField::BackgroundMaxTurns),
                            "subagentMaxTurns" | "subagent_max_turns" => Ok(GeneratedField::SubagentMaxTurns),
                            "subagentTimeoutSeconds" | "subagent_timeout_seconds" => Ok(GeneratedField::SubagentTimeoutSeconds),
                            "customContextLimit" | "custom_context_limit" => Ok(GeneratedField::CustomContextLimit),
                            "contextCharLimit" | "context_char_limit" => Ok(GeneratedField::ContextCharLimit),
                            "contextSoftCapTokens" | "context_soft_cap_tokens" => Ok(GeneratedField::ContextSoftCapTokens),
                            "autoWake" | "auto_wake" => Ok(GeneratedField::AutoWake),
                            "headlessBackground" | "headless_background" => Ok(GeneratedField::HeadlessBackground),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ExecutionPolicy;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ExecutionPolicy")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ExecutionPolicy, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut permission_mode__ = None;
                let mut sandbox__ = None;
                let mut allowed_command_prefixes__ = None;
                let mut denied_command_prefixes__ = None;
                let mut max_rounds__ = None;
                let mut interrupt_timeout_sec__ = None;
                let mut max_artifact_bytes__ = None;
                let mut goal_condition__ = None;
                let mut checkpoints_enabled__ = None;
                let mut hooks__ = None;
                let mut custom_system_prompt__ = None;
                let mut plan_mode__ = None;
                let mut limit_turns__ = None;
                let mut doom_loop_protection__ = None;
                let mut background_max_turns__ = None;
                let mut subagent_max_turns__ = None;
                let mut subagent_timeout_seconds__ = None;
                let mut custom_context_limit__ = None;
                let mut context_char_limit__ = None;
                let mut context_soft_cap_tokens__ = None;
                let mut auto_wake__ = None;
                let mut headless_background__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::PermissionMode => {
                            if permission_mode__.is_some() {
                                return Err(serde::de::Error::duplicate_field("permissionMode"));
                            }
                            permission_mode__ = Some(map_.next_value::<PermissionMode>()? as i32);
                        }
                        GeneratedField::Sandbox => {
                            if sandbox__.is_some() {
                                return Err(serde::de::Error::duplicate_field("sandbox"));
                            }
                            sandbox__ = map_.next_value()?;
                        }
                        GeneratedField::AllowedCommandPrefixes => {
                            if allowed_command_prefixes__.is_some() {
                                return Err(serde::de::Error::duplicate_field("allowedCommandPrefixes"));
                            }
                            allowed_command_prefixes__ = Some(map_.next_value()?);
                        }
                        GeneratedField::DeniedCommandPrefixes => {
                            if denied_command_prefixes__.is_some() {
                                return Err(serde::de::Error::duplicate_field("deniedCommandPrefixes"));
                            }
                            denied_command_prefixes__ = Some(map_.next_value()?);
                        }
                        GeneratedField::MaxRounds => {
                            if max_rounds__.is_some() {
                                return Err(serde::de::Error::duplicate_field("maxRounds"));
                            }
                            max_rounds__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::InterruptTimeoutSec => {
                            if interrupt_timeout_sec__.is_some() {
                                return Err(serde::de::Error::duplicate_field("interruptTimeoutSec"));
                            }
                            interrupt_timeout_sec__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::MaxArtifactBytes => {
                            if max_artifact_bytes__.is_some() {
                                return Err(serde::de::Error::duplicate_field("maxArtifactBytes"));
                            }
                            max_artifact_bytes__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::GoalCondition => {
                            if goal_condition__.is_some() {
                                return Err(serde::de::Error::duplicate_field("goalCondition"));
                            }
                            goal_condition__ = Some(map_.next_value()?);
                        }
                        GeneratedField::CheckpointsEnabled => {
                            if checkpoints_enabled__.is_some() {
                                return Err(serde::de::Error::duplicate_field("checkpointsEnabled"));
                            }
                            checkpoints_enabled__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Hooks => {
                            if hooks__.is_some() {
                                return Err(serde::de::Error::duplicate_field("hooks"));
                            }
                            hooks__ = Some(map_.next_value()?);
                        }
                        GeneratedField::CustomSystemPrompt => {
                            if custom_system_prompt__.is_some() {
                                return Err(serde::de::Error::duplicate_field("customSystemPrompt"));
                            }
                            custom_system_prompt__ = Some(map_.next_value()?);
                        }
                        GeneratedField::PlanMode => {
                            if plan_mode__.is_some() {
                                return Err(serde::de::Error::duplicate_field("planMode"));
                            }
                            plan_mode__ = Some(map_.next_value()?);
                        }
                        GeneratedField::LimitTurns => {
                            if limit_turns__.is_some() {
                                return Err(serde::de::Error::duplicate_field("limitTurns"));
                            }
                            limit_turns__ = map_.next_value()?;
                        }
                        GeneratedField::DoomLoopProtection => {
                            if doom_loop_protection__.is_some() {
                                return Err(serde::de::Error::duplicate_field("doomLoopProtection"));
                            }
                            doom_loop_protection__ = map_.next_value()?;
                        }
                        GeneratedField::BackgroundMaxTurns => {
                            if background_max_turns__.is_some() {
                                return Err(serde::de::Error::duplicate_field("backgroundMaxTurns"));
                            }
                            background_max_turns__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::SubagentMaxTurns => {
                            if subagent_max_turns__.is_some() {
                                return Err(serde::de::Error::duplicate_field("subagentMaxTurns"));
                            }
                            subagent_max_turns__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::SubagentTimeoutSeconds => {
                            if subagent_timeout_seconds__.is_some() {
                                return Err(serde::de::Error::duplicate_field("subagentTimeoutSeconds"));
                            }
                            subagent_timeout_seconds__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::CustomContextLimit => {
                            if custom_context_limit__.is_some() {
                                return Err(serde::de::Error::duplicate_field("customContextLimit"));
                            }
                            custom_context_limit__ = Some(map_.next_value()?);
                        }
                        GeneratedField::ContextCharLimit => {
                            if context_char_limit__.is_some() {
                                return Err(serde::de::Error::duplicate_field("contextCharLimit"));
                            }
                            context_char_limit__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::ContextSoftCapTokens => {
                            if context_soft_cap_tokens__.is_some() {
                                return Err(serde::de::Error::duplicate_field("contextSoftCapTokens"));
                            }
                            context_soft_cap_tokens__ = 
                                map_.next_value::<::std::option::Option<::pbjson::private::NumberDeserialize<_>>>()?.map(|x| x.0)
                            ;
                        }
                        GeneratedField::AutoWake => {
                            if auto_wake__.is_some() {
                                return Err(serde::de::Error::duplicate_field("autoWake"));
                            }
                            auto_wake__ = map_.next_value()?;
                        }
                        GeneratedField::HeadlessBackground => {
                            if headless_background__.is_some() {
                                return Err(serde::de::Error::duplicate_field("headlessBackground"));
                            }
                            headless_background__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(ExecutionPolicy {
                    permission_mode: permission_mode__.unwrap_or_default(),
                    sandbox: sandbox__,
                    allowed_command_prefixes: allowed_command_prefixes__.unwrap_or_default(),
                    denied_command_prefixes: denied_command_prefixes__.unwrap_or_default(),
                    max_rounds: max_rounds__.unwrap_or_default(),
                    interrupt_timeout_sec: interrupt_timeout_sec__.unwrap_or_default(),
                    max_artifact_bytes: max_artifact_bytes__.unwrap_or_default(),
                    goal_condition: goal_condition__.unwrap_or_default(),
                    checkpoints_enabled: checkpoints_enabled__.unwrap_or_default(),
                    hooks: hooks__.unwrap_or_default(),
                    custom_system_prompt: custom_system_prompt__.unwrap_or_default(),
                    plan_mode: plan_mode__.unwrap_or_default(),
                    limit_turns: limit_turns__,
                    doom_loop_protection: doom_loop_protection__,
                    background_max_turns: background_max_turns__.unwrap_or_default(),
                    subagent_max_turns: subagent_max_turns__.unwrap_or_default(),
                    subagent_timeout_seconds: subagent_timeout_seconds__.unwrap_or_default(),
                    custom_context_limit: custom_context_limit__.unwrap_or_default(),
                    context_char_limit: context_char_limit__.unwrap_or_default(),
                    context_soft_cap_tokens: context_soft_cap_tokens__,
                    auto_wake: auto_wake__,
                    headless_background: headless_background__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ExecutionPolicy", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for FileChangeDiff {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.path.is_empty() {
            len += 1;
        }
        if !self.unified_diff.is_empty() {
            len += 1;
        }
        if !self.change_kind.is_empty() {
            len += 1;
        }
        if !self.tool_name.is_empty() {
            len += 1;
        }
        if self.timestamp_unix_ms != 0 {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.FileChangeDiff", len)?;
        if !self.path.is_empty() {
            struct_ser.serialize_field("path", &self.path)?;
        }
        if !self.unified_diff.is_empty() {
            struct_ser.serialize_field("unifiedDiff", &self.unified_diff)?;
        }
        if !self.change_kind.is_empty() {
            struct_ser.serialize_field("changeKind", &self.change_kind)?;
        }
        if !self.tool_name.is_empty() {
            struct_ser.serialize_field("toolName", &self.tool_name)?;
        }
        if self.timestamp_unix_ms != 0 {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("timestampUnixMs", ToString::to_string(&self.timestamp_unix_ms).as_str())?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for FileChangeDiff {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "path",
            "unified_diff",
            "unifiedDiff",
            "change_kind",
            "changeKind",
            "tool_name",
            "toolName",
            "timestamp_unix_ms",
            "timestampUnixMs",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Path,
            UnifiedDiff,
            ChangeKind,
            ToolName,
            TimestampUnixMs,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "path" => Ok(GeneratedField::Path),
                            "unifiedDiff" | "unified_diff" => Ok(GeneratedField::UnifiedDiff),
                            "changeKind" | "change_kind" => Ok(GeneratedField::ChangeKind),
                            "toolName" | "tool_name" => Ok(GeneratedField::ToolName),
                            "timestampUnixMs" | "timestamp_unix_ms" => Ok(GeneratedField::TimestampUnixMs),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = FileChangeDiff;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.FileChangeDiff")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<FileChangeDiff, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut path__ = None;
                let mut unified_diff__ = None;
                let mut change_kind__ = None;
                let mut tool_name__ = None;
                let mut timestamp_unix_ms__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Path => {
                            if path__.is_some() {
                                return Err(serde::de::Error::duplicate_field("path"));
                            }
                            path__ = Some(map_.next_value()?);
                        }
                        GeneratedField::UnifiedDiff => {
                            if unified_diff__.is_some() {
                                return Err(serde::de::Error::duplicate_field("unifiedDiff"));
                            }
                            unified_diff__ = Some(map_.next_value()?);
                        }
                        GeneratedField::ChangeKind => {
                            if change_kind__.is_some() {
                                return Err(serde::de::Error::duplicate_field("changeKind"));
                            }
                            change_kind__ = Some(map_.next_value()?);
                        }
                        GeneratedField::ToolName => {
                            if tool_name__.is_some() {
                                return Err(serde::de::Error::duplicate_field("toolName"));
                            }
                            tool_name__ = Some(map_.next_value()?);
                        }
                        GeneratedField::TimestampUnixMs => {
                            if timestamp_unix_ms__.is_some() {
                                return Err(serde::de::Error::duplicate_field("timestampUnixMs"));
                            }
                            timestamp_unix_ms__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                    }
                }
                Ok(FileChangeDiff {
                    path: path__.unwrap_or_default(),
                    unified_diff: unified_diff__.unwrap_or_default(),
                    change_kind: change_kind__.unwrap_or_default(),
                    tool_name: tool_name__.unwrap_or_default(),
                    timestamp_unix_ms: timestamp_unix_ms__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.FileChangeDiff", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for GetControlUpdateStatusRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.check_remote {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.GetControlUpdateStatusRequest", len)?;
        if self.check_remote {
            struct_ser.serialize_field("checkRemote", &self.check_remote)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for GetControlUpdateStatusRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "check_remote",
            "checkRemote",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            CheckRemote,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "checkRemote" | "check_remote" => Ok(GeneratedField::CheckRemote),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = GetControlUpdateStatusRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.GetControlUpdateStatusRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<GetControlUpdateStatusRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut check_remote__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::CheckRemote => {
                            if check_remote__.is_some() {
                                return Err(serde::de::Error::duplicate_field("checkRemote"));
                            }
                            check_remote__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(GetControlUpdateStatusRequest {
                    check_remote: check_remote__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.GetControlUpdateStatusRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for GetControlUpdateStatusResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.status.is_some() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.GetControlUpdateStatusResponse", len)?;
        if let Some(v) = self.status.as_ref() {
            struct_ser.serialize_field("status", v)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for GetControlUpdateStatusResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "status",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Status,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "status" => Ok(GeneratedField::Status),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = GetControlUpdateStatusResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.GetControlUpdateStatusResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<GetControlUpdateStatusResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut status__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Status => {
                            if status__.is_some() {
                                return Err(serde::de::Error::duplicate_field("status"));
                            }
                            status__ = map_.next_value()?;
                        }
                    }
                }
                Ok(GetControlUpdateStatusResponse {
                    status: status__,
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.GetControlUpdateStatusResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for GetGitHubAppStatusRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let len = 0;
        let struct_ser = serializer.serialize_struct("harness.v1.GetGitHubAppStatusRequest", len)?;
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for GetGitHubAppStatusRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                            Err(serde::de::Error::unknown_field(value, FIELDS))
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = GetGitHubAppStatusRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.GetGitHubAppStatusRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<GetGitHubAppStatusRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                while map_.next_key::<GeneratedField>()?.is_some() {
                    let _ = map_.next_value::<serde::de::IgnoredAny>()?;
                }
                Ok(GetGitHubAppStatusRequest {
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.GetGitHubAppStatusRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for GetGitHubAppStatusResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.status.is_some() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.GetGitHubAppStatusResponse", len)?;
        if let Some(v) = self.status.as_ref() {
            struct_ser.serialize_field("status", v)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for GetGitHubAppStatusResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "status",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Status,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "status" => Ok(GeneratedField::Status),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = GetGitHubAppStatusResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.GetGitHubAppStatusResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<GetGitHubAppStatusResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut status__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Status => {
                            if status__.is_some() {
                                return Err(serde::de::Error::duplicate_field("status"));
                            }
                            status__ = map_.next_value()?;
                        }
                    }
                }
                Ok(GetGitHubAppStatusResponse {
                    status: status__,
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.GetGitHubAppStatusResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for GetRunRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.run_id.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.GetRunRequest", len)?;
        if !self.run_id.is_empty() {
            struct_ser.serialize_field("runId", &self.run_id)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for GetRunRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "run_id",
            "runId",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            RunId,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "runId" | "run_id" => Ok(GeneratedField::RunId),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = GetRunRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.GetRunRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<GetRunRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut run_id__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::RunId => {
                            if run_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("runId"));
                            }
                            run_id__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(GetRunRequest {
                    run_id: run_id__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.GetRunRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for GetRunResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.run.is_some() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.GetRunResponse", len)?;
        if let Some(v) = self.run.as_ref() {
            struct_ser.serialize_field("run", v)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for GetRunResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "run",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Run,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "run" => Ok(GeneratedField::Run),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = GetRunResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.GetRunResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<GetRunResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut run__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Run => {
                            if run__.is_some() {
                                return Err(serde::de::Error::duplicate_field("run"));
                            }
                            run__ = map_.next_value()?;
                        }
                    }
                }
                Ok(GetRunResponse {
                    run: run__,
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.GetRunResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for GetSessionRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.session_id.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.GetSessionRequest", len)?;
        if !self.session_id.is_empty() {
            struct_ser.serialize_field("sessionId", &self.session_id)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for GetSessionRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "session_id",
            "sessionId",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            SessionId,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "sessionId" | "session_id" => Ok(GeneratedField::SessionId),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = GetSessionRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.GetSessionRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<GetSessionRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut session_id__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::SessionId => {
                            if session_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("sessionId"));
                            }
                            session_id__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(GetSessionRequest {
                    session_id: session_id__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.GetSessionRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for GetSessionResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.session.is_some() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.GetSessionResponse", len)?;
        if let Some(v) = self.session.as_ref() {
            struct_ser.serialize_field("session", v)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for GetSessionResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "session",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Session,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "session" => Ok(GeneratedField::Session),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = GetSessionResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.GetSessionResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<GetSessionResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut session__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Session => {
                            if session__.is_some() {
                                return Err(serde::de::Error::duplicate_field("session"));
                            }
                            session__ = map_.next_value()?;
                        }
                    }
                }
                Ok(GetSessionResponse {
                    session: session__,
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.GetSessionResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for GetSystemInfoRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let len = 0;
        let struct_ser = serializer.serialize_struct("harness.v1.GetSystemInfoRequest", len)?;
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for GetSystemInfoRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                            Err(serde::de::Error::unknown_field(value, FIELDS))
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = GetSystemInfoRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.GetSystemInfoRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<GetSystemInfoRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                while map_.next_key::<GeneratedField>()?.is_some() {
                    let _ = map_.next_value::<serde::de::IgnoredAny>()?;
                }
                Ok(GetSystemInfoRequest {
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.GetSystemInfoRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for GetSystemInfoResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.api_version.is_empty() {
            len += 1;
        }
        if !self.min_compatible_version.is_empty() {
            len += 1;
        }
        if self.mode != 0 {
            len += 1;
        }
        if !self.instance_id.is_empty() {
            len += 1;
        }
        if !self.os.is_empty() {
            len += 1;
        }
        if !self.arch.is_empty() {
            len += 1;
        }
        if !self.default_workspace_path.is_empty() {
            len += 1;
        }
        if self.online_workers != 0 {
            len += 1;
        }
        if !self.build_version.is_empty() {
            len += 1;
        }
        if !self.build_commit.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.GetSystemInfoResponse", len)?;
        if !self.api_version.is_empty() {
            struct_ser.serialize_field("apiVersion", &self.api_version)?;
        }
        if !self.min_compatible_version.is_empty() {
            struct_ser.serialize_field("minCompatibleVersion", &self.min_compatible_version)?;
        }
        if self.mode != 0 {
            let v = EndpointMode::try_from(self.mode)
                .map_err(|_| serde::ser::Error::custom(format!("Invalid variant {}", self.mode)))?;
            struct_ser.serialize_field("mode", &v)?;
        }
        if !self.instance_id.is_empty() {
            struct_ser.serialize_field("instanceId", &self.instance_id)?;
        }
        if !self.os.is_empty() {
            struct_ser.serialize_field("os", &self.os)?;
        }
        if !self.arch.is_empty() {
            struct_ser.serialize_field("arch", &self.arch)?;
        }
        if !self.default_workspace_path.is_empty() {
            struct_ser.serialize_field("defaultWorkspacePath", &self.default_workspace_path)?;
        }
        if self.online_workers != 0 {
            struct_ser.serialize_field("onlineWorkers", &self.online_workers)?;
        }
        if !self.build_version.is_empty() {
            struct_ser.serialize_field("buildVersion", &self.build_version)?;
        }
        if !self.build_commit.is_empty() {
            struct_ser.serialize_field("buildCommit", &self.build_commit)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for GetSystemInfoResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "api_version",
            "apiVersion",
            "min_compatible_version",
            "minCompatibleVersion",
            "mode",
            "instance_id",
            "instanceId",
            "os",
            "arch",
            "default_workspace_path",
            "defaultWorkspacePath",
            "online_workers",
            "onlineWorkers",
            "build_version",
            "buildVersion",
            "build_commit",
            "buildCommit",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            ApiVersion,
            MinCompatibleVersion,
            Mode,
            InstanceId,
            Os,
            Arch,
            DefaultWorkspacePath,
            OnlineWorkers,
            BuildVersion,
            BuildCommit,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "apiVersion" | "api_version" => Ok(GeneratedField::ApiVersion),
                            "minCompatibleVersion" | "min_compatible_version" => Ok(GeneratedField::MinCompatibleVersion),
                            "mode" => Ok(GeneratedField::Mode),
                            "instanceId" | "instance_id" => Ok(GeneratedField::InstanceId),
                            "os" => Ok(GeneratedField::Os),
                            "arch" => Ok(GeneratedField::Arch),
                            "defaultWorkspacePath" | "default_workspace_path" => Ok(GeneratedField::DefaultWorkspacePath),
                            "onlineWorkers" | "online_workers" => Ok(GeneratedField::OnlineWorkers),
                            "buildVersion" | "build_version" => Ok(GeneratedField::BuildVersion),
                            "buildCommit" | "build_commit" => Ok(GeneratedField::BuildCommit),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = GetSystemInfoResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.GetSystemInfoResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<GetSystemInfoResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut api_version__ = None;
                let mut min_compatible_version__ = None;
                let mut mode__ = None;
                let mut instance_id__ = None;
                let mut os__ = None;
                let mut arch__ = None;
                let mut default_workspace_path__ = None;
                let mut online_workers__ = None;
                let mut build_version__ = None;
                let mut build_commit__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::ApiVersion => {
                            if api_version__.is_some() {
                                return Err(serde::de::Error::duplicate_field("apiVersion"));
                            }
                            api_version__ = Some(map_.next_value()?);
                        }
                        GeneratedField::MinCompatibleVersion => {
                            if min_compatible_version__.is_some() {
                                return Err(serde::de::Error::duplicate_field("minCompatibleVersion"));
                            }
                            min_compatible_version__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Mode => {
                            if mode__.is_some() {
                                return Err(serde::de::Error::duplicate_field("mode"));
                            }
                            mode__ = Some(map_.next_value::<EndpointMode>()? as i32);
                        }
                        GeneratedField::InstanceId => {
                            if instance_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("instanceId"));
                            }
                            instance_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Os => {
                            if os__.is_some() {
                                return Err(serde::de::Error::duplicate_field("os"));
                            }
                            os__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Arch => {
                            if arch__.is_some() {
                                return Err(serde::de::Error::duplicate_field("arch"));
                            }
                            arch__ = Some(map_.next_value()?);
                        }
                        GeneratedField::DefaultWorkspacePath => {
                            if default_workspace_path__.is_some() {
                                return Err(serde::de::Error::duplicate_field("defaultWorkspacePath"));
                            }
                            default_workspace_path__ = Some(map_.next_value()?);
                        }
                        GeneratedField::OnlineWorkers => {
                            if online_workers__.is_some() {
                                return Err(serde::de::Error::duplicate_field("onlineWorkers"));
                            }
                            online_workers__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::BuildVersion => {
                            if build_version__.is_some() {
                                return Err(serde::de::Error::duplicate_field("buildVersion"));
                            }
                            build_version__ = Some(map_.next_value()?);
                        }
                        GeneratedField::BuildCommit => {
                            if build_commit__.is_some() {
                                return Err(serde::de::Error::duplicate_field("buildCommit"));
                            }
                            build_commit__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(GetSystemInfoResponse {
                    api_version: api_version__.unwrap_or_default(),
                    min_compatible_version: min_compatible_version__.unwrap_or_default(),
                    mode: mode__.unwrap_or_default(),
                    instance_id: instance_id__.unwrap_or_default(),
                    os: os__.unwrap_or_default(),
                    arch: arch__.unwrap_or_default(),
                    default_workspace_path: default_workspace_path__.unwrap_or_default(),
                    online_workers: online_workers__.unwrap_or_default(),
                    build_version: build_version__.unwrap_or_default(),
                    build_commit: build_commit__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.GetSystemInfoResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for GitHubAppStatus {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.configured {
            len += 1;
        }
        if !self.app_id.is_empty() {
            len += 1;
        }
        if !self.app_slug.is_empty() {
            len += 1;
        }
        if !self.installation_id.is_empty() {
            len += 1;
        }
        if !self.account_login.is_empty() {
            len += 1;
        }
        if !self.repository_selection.is_empty() {
            len += 1;
        }
        if !self.repositories.is_empty() {
            len += 1;
        }
        if self.token_valid {
            len += 1;
        }
        if self.token_expires_at_unix_ms != 0 {
            len += 1;
        }
        if self.updated_at_unix_ms != 0 {
            len += 1;
        }
        if !self.last_error.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.GitHubAppStatus", len)?;
        if self.configured {
            struct_ser.serialize_field("configured", &self.configured)?;
        }
        if !self.app_id.is_empty() {
            struct_ser.serialize_field("appId", &self.app_id)?;
        }
        if !self.app_slug.is_empty() {
            struct_ser.serialize_field("appSlug", &self.app_slug)?;
        }
        if !self.installation_id.is_empty() {
            struct_ser.serialize_field("installationId", &self.installation_id)?;
        }
        if !self.account_login.is_empty() {
            struct_ser.serialize_field("accountLogin", &self.account_login)?;
        }
        if !self.repository_selection.is_empty() {
            struct_ser.serialize_field("repositorySelection", &self.repository_selection)?;
        }
        if !self.repositories.is_empty() {
            struct_ser.serialize_field("repositories", &self.repositories)?;
        }
        if self.token_valid {
            struct_ser.serialize_field("tokenValid", &self.token_valid)?;
        }
        if self.token_expires_at_unix_ms != 0 {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("tokenExpiresAtUnixMs", ToString::to_string(&self.token_expires_at_unix_ms).as_str())?;
        }
        if self.updated_at_unix_ms != 0 {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("updatedAtUnixMs", ToString::to_string(&self.updated_at_unix_ms).as_str())?;
        }
        if !self.last_error.is_empty() {
            struct_ser.serialize_field("lastError", &self.last_error)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for GitHubAppStatus {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "configured",
            "app_id",
            "appId",
            "app_slug",
            "appSlug",
            "installation_id",
            "installationId",
            "account_login",
            "accountLogin",
            "repository_selection",
            "repositorySelection",
            "repositories",
            "token_valid",
            "tokenValid",
            "token_expires_at_unix_ms",
            "tokenExpiresAtUnixMs",
            "updated_at_unix_ms",
            "updatedAtUnixMs",
            "last_error",
            "lastError",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Configured,
            AppId,
            AppSlug,
            InstallationId,
            AccountLogin,
            RepositorySelection,
            Repositories,
            TokenValid,
            TokenExpiresAtUnixMs,
            UpdatedAtUnixMs,
            LastError,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "configured" => Ok(GeneratedField::Configured),
                            "appId" | "app_id" => Ok(GeneratedField::AppId),
                            "appSlug" | "app_slug" => Ok(GeneratedField::AppSlug),
                            "installationId" | "installation_id" => Ok(GeneratedField::InstallationId),
                            "accountLogin" | "account_login" => Ok(GeneratedField::AccountLogin),
                            "repositorySelection" | "repository_selection" => Ok(GeneratedField::RepositorySelection),
                            "repositories" => Ok(GeneratedField::Repositories),
                            "tokenValid" | "token_valid" => Ok(GeneratedField::TokenValid),
                            "tokenExpiresAtUnixMs" | "token_expires_at_unix_ms" => Ok(GeneratedField::TokenExpiresAtUnixMs),
                            "updatedAtUnixMs" | "updated_at_unix_ms" => Ok(GeneratedField::UpdatedAtUnixMs),
                            "lastError" | "last_error" => Ok(GeneratedField::LastError),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = GitHubAppStatus;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.GitHubAppStatus")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<GitHubAppStatus, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut configured__ = None;
                let mut app_id__ = None;
                let mut app_slug__ = None;
                let mut installation_id__ = None;
                let mut account_login__ = None;
                let mut repository_selection__ = None;
                let mut repositories__ = None;
                let mut token_valid__ = None;
                let mut token_expires_at_unix_ms__ = None;
                let mut updated_at_unix_ms__ = None;
                let mut last_error__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Configured => {
                            if configured__.is_some() {
                                return Err(serde::de::Error::duplicate_field("configured"));
                            }
                            configured__ = Some(map_.next_value()?);
                        }
                        GeneratedField::AppId => {
                            if app_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("appId"));
                            }
                            app_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::AppSlug => {
                            if app_slug__.is_some() {
                                return Err(serde::de::Error::duplicate_field("appSlug"));
                            }
                            app_slug__ = Some(map_.next_value()?);
                        }
                        GeneratedField::InstallationId => {
                            if installation_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("installationId"));
                            }
                            installation_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::AccountLogin => {
                            if account_login__.is_some() {
                                return Err(serde::de::Error::duplicate_field("accountLogin"));
                            }
                            account_login__ = Some(map_.next_value()?);
                        }
                        GeneratedField::RepositorySelection => {
                            if repository_selection__.is_some() {
                                return Err(serde::de::Error::duplicate_field("repositorySelection"));
                            }
                            repository_selection__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Repositories => {
                            if repositories__.is_some() {
                                return Err(serde::de::Error::duplicate_field("repositories"));
                            }
                            repositories__ = Some(map_.next_value()?);
                        }
                        GeneratedField::TokenValid => {
                            if token_valid__.is_some() {
                                return Err(serde::de::Error::duplicate_field("tokenValid"));
                            }
                            token_valid__ = Some(map_.next_value()?);
                        }
                        GeneratedField::TokenExpiresAtUnixMs => {
                            if token_expires_at_unix_ms__.is_some() {
                                return Err(serde::de::Error::duplicate_field("tokenExpiresAtUnixMs"));
                            }
                            token_expires_at_unix_ms__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::UpdatedAtUnixMs => {
                            if updated_at_unix_ms__.is_some() {
                                return Err(serde::de::Error::duplicate_field("updatedAtUnixMs"));
                            }
                            updated_at_unix_ms__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::LastError => {
                            if last_error__.is_some() {
                                return Err(serde::de::Error::duplicate_field("lastError"));
                            }
                            last_error__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(GitHubAppStatus {
                    configured: configured__.unwrap_or_default(),
                    app_id: app_id__.unwrap_or_default(),
                    app_slug: app_slug__.unwrap_or_default(),
                    installation_id: installation_id__.unwrap_or_default(),
                    account_login: account_login__.unwrap_or_default(),
                    repository_selection: repository_selection__.unwrap_or_default(),
                    repositories: repositories__.unwrap_or_default(),
                    token_valid: token_valid__.unwrap_or_default(),
                    token_expires_at_unix_ms: token_expires_at_unix_ms__.unwrap_or_default(),
                    updated_at_unix_ms: updated_at_unix_ms__.unwrap_or_default(),
                    last_error: last_error__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.GitHubAppStatus", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for GitOutcome {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.head_sha.is_empty() {
            len += 1;
        }
        if !self.branch.is_empty() {
            len += 1;
        }
        if self.pushed {
            len += 1;
        }
        if !self.uncommitted_diff_patch.is_empty() {
            len += 1;
        }
        if !self.changed_files.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.GitOutcome", len)?;
        if !self.head_sha.is_empty() {
            struct_ser.serialize_field("headSha", &self.head_sha)?;
        }
        if !self.branch.is_empty() {
            struct_ser.serialize_field("branch", &self.branch)?;
        }
        if self.pushed {
            struct_ser.serialize_field("pushed", &self.pushed)?;
        }
        if !self.uncommitted_diff_patch.is_empty() {
            struct_ser.serialize_field("uncommittedDiffPatch", &self.uncommitted_diff_patch)?;
        }
        if !self.changed_files.is_empty() {
            struct_ser.serialize_field("changedFiles", &self.changed_files)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for GitOutcome {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "head_sha",
            "headSha",
            "branch",
            "pushed",
            "uncommitted_diff_patch",
            "uncommittedDiffPatch",
            "changed_files",
            "changedFiles",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            HeadSha,
            Branch,
            Pushed,
            UncommittedDiffPatch,
            ChangedFiles,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "headSha" | "head_sha" => Ok(GeneratedField::HeadSha),
                            "branch" => Ok(GeneratedField::Branch),
                            "pushed" => Ok(GeneratedField::Pushed),
                            "uncommittedDiffPatch" | "uncommitted_diff_patch" => Ok(GeneratedField::UncommittedDiffPatch),
                            "changedFiles" | "changed_files" => Ok(GeneratedField::ChangedFiles),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = GitOutcome;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.GitOutcome")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<GitOutcome, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut head_sha__ = None;
                let mut branch__ = None;
                let mut pushed__ = None;
                let mut uncommitted_diff_patch__ = None;
                let mut changed_files__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::HeadSha => {
                            if head_sha__.is_some() {
                                return Err(serde::de::Error::duplicate_field("headSha"));
                            }
                            head_sha__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Branch => {
                            if branch__.is_some() {
                                return Err(serde::de::Error::duplicate_field("branch"));
                            }
                            branch__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Pushed => {
                            if pushed__.is_some() {
                                return Err(serde::de::Error::duplicate_field("pushed"));
                            }
                            pushed__ = Some(map_.next_value()?);
                        }
                        GeneratedField::UncommittedDiffPatch => {
                            if uncommitted_diff_patch__.is_some() {
                                return Err(serde::de::Error::duplicate_field("uncommittedDiffPatch"));
                            }
                            uncommitted_diff_patch__ = Some(map_.next_value()?);
                        }
                        GeneratedField::ChangedFiles => {
                            if changed_files__.is_some() {
                                return Err(serde::de::Error::duplicate_field("changedFiles"));
                            }
                            changed_files__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(GitOutcome {
                    head_sha: head_sha__.unwrap_or_default(),
                    branch: branch__.unwrap_or_default(),
                    pushed: pushed__.unwrap_or_default(),
                    uncommitted_diff_patch: uncommitted_diff_patch__.unwrap_or_default(),
                    changed_files: changed_files__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.GitOutcome", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for GitWorkspace {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.repo_url.is_empty() {
            len += 1;
        }
        if !self.r#ref.is_empty() {
            len += 1;
        }
        if !self.git_username.is_empty() {
            len += 1;
        }
        if !self.git_secret.is_empty() {
            len += 1;
        }
        if !self.base_diff_patch.is_empty() {
            len += 1;
        }
        if !self.push_target_branch.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.GitWorkspace", len)?;
        if !self.repo_url.is_empty() {
            struct_ser.serialize_field("repoUrl", &self.repo_url)?;
        }
        if !self.r#ref.is_empty() {
            struct_ser.serialize_field("ref", &self.r#ref)?;
        }
        if !self.git_username.is_empty() {
            struct_ser.serialize_field("gitUsername", &self.git_username)?;
        }
        if !self.git_secret.is_empty() {
            struct_ser.serialize_field("gitSecret", &self.git_secret)?;
        }
        if !self.base_diff_patch.is_empty() {
            struct_ser.serialize_field("baseDiffPatch", &self.base_diff_patch)?;
        }
        if !self.push_target_branch.is_empty() {
            struct_ser.serialize_field("pushTargetBranch", &self.push_target_branch)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for GitWorkspace {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "repo_url",
            "repoUrl",
            "ref",
            "git_username",
            "gitUsername",
            "git_secret",
            "gitSecret",
            "base_diff_patch",
            "baseDiffPatch",
            "push_target_branch",
            "pushTargetBranch",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            RepoUrl,
            Ref,
            GitUsername,
            GitSecret,
            BaseDiffPatch,
            PushTargetBranch,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "repoUrl" | "repo_url" => Ok(GeneratedField::RepoUrl),
                            "ref" => Ok(GeneratedField::Ref),
                            "gitUsername" | "git_username" => Ok(GeneratedField::GitUsername),
                            "gitSecret" | "git_secret" => Ok(GeneratedField::GitSecret),
                            "baseDiffPatch" | "base_diff_patch" => Ok(GeneratedField::BaseDiffPatch),
                            "pushTargetBranch" | "push_target_branch" => Ok(GeneratedField::PushTargetBranch),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = GitWorkspace;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.GitWorkspace")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<GitWorkspace, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut repo_url__ = None;
                let mut r#ref__ = None;
                let mut git_username__ = None;
                let mut git_secret__ = None;
                let mut base_diff_patch__ = None;
                let mut push_target_branch__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::RepoUrl => {
                            if repo_url__.is_some() {
                                return Err(serde::de::Error::duplicate_field("repoUrl"));
                            }
                            repo_url__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Ref => {
                            if r#ref__.is_some() {
                                return Err(serde::de::Error::duplicate_field("ref"));
                            }
                            r#ref__ = Some(map_.next_value()?);
                        }
                        GeneratedField::GitUsername => {
                            if git_username__.is_some() {
                                return Err(serde::de::Error::duplicate_field("gitUsername"));
                            }
                            git_username__ = Some(map_.next_value()?);
                        }
                        GeneratedField::GitSecret => {
                            if git_secret__.is_some() {
                                return Err(serde::de::Error::duplicate_field("gitSecret"));
                            }
                            git_secret__ = Some(map_.next_value()?);
                        }
                        GeneratedField::BaseDiffPatch => {
                            if base_diff_patch__.is_some() {
                                return Err(serde::de::Error::duplicate_field("baseDiffPatch"));
                            }
                            base_diff_patch__ = Some(map_.next_value()?);
                        }
                        GeneratedField::PushTargetBranch => {
                            if push_target_branch__.is_some() {
                                return Err(serde::de::Error::duplicate_field("pushTargetBranch"));
                            }
                            push_target_branch__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(GitWorkspace {
                    repo_url: repo_url__.unwrap_or_default(),
                    r#ref: r#ref__.unwrap_or_default(),
                    git_username: git_username__.unwrap_or_default(),
                    git_secret: git_secret__.unwrap_or_default(),
                    base_diff_patch: base_diff_patch__.unwrap_or_default(),
                    push_target_branch: push_target_branch__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.GitWorkspace", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for HookStage {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let variant = match self {
            Self::Unspecified => "HOOK_STAGE_UNSPECIFIED",
            Self::UserPromptSubmit => "HOOK_STAGE_USER_PROMPT_SUBMIT",
            Self::PreToolUse => "HOOK_STAGE_PRE_TOOL_USE",
            Self::PostToolUse => "HOOK_STAGE_POST_TOOL_USE",
            Self::Stop => "HOOK_STAGE_STOP",
        };
        serializer.serialize_str(variant)
    }
}
impl<'de> serde::Deserialize<'de> for HookStage {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "HOOK_STAGE_UNSPECIFIED",
            "HOOK_STAGE_USER_PROMPT_SUBMIT",
            "HOOK_STAGE_PRE_TOOL_USE",
            "HOOK_STAGE_POST_TOOL_USE",
            "HOOK_STAGE_STOP",
        ];

        struct GeneratedVisitor;

        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = HookStage;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(formatter, "expected one of: {:?}", &FIELDS)
            }

            fn visit_i64<E>(self, v: i64) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                i32::try_from(v)
                    .ok()
                    .and_then(|x| x.try_into().ok())
                    .ok_or_else(|| {
                        serde::de::Error::invalid_value(serde::de::Unexpected::Signed(v), &self)
                    })
            }

            fn visit_u64<E>(self, v: u64) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                i32::try_from(v)
                    .ok()
                    .and_then(|x| x.try_into().ok())
                    .ok_or_else(|| {
                        serde::de::Error::invalid_value(serde::de::Unexpected::Unsigned(v), &self)
                    })
            }

            fn visit_str<E>(self, value: &str) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                match value {
                    "HOOK_STAGE_UNSPECIFIED" => Ok(HookStage::Unspecified),
                    "HOOK_STAGE_USER_PROMPT_SUBMIT" => Ok(HookStage::UserPromptSubmit),
                    "HOOK_STAGE_PRE_TOOL_USE" => Ok(HookStage::PreToolUse),
                    "HOOK_STAGE_POST_TOOL_USE" => Ok(HookStage::PostToolUse),
                    "HOOK_STAGE_STOP" => Ok(HookStage::Stop),
                    _ => Err(serde::de::Error::unknown_variant(value, FIELDS)),
                }
            }
        }
        deserializer.deserialize_any(GeneratedVisitor)
    }
}
impl serde::Serialize for HttpMcp {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.url.is_empty() {
            len += 1;
        }
        if !self.headers.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.HttpMcp", len)?;
        if !self.url.is_empty() {
            struct_ser.serialize_field("url", &self.url)?;
        }
        if !self.headers.is_empty() {
            struct_ser.serialize_field("headers", &self.headers)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for HttpMcp {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "url",
            "headers",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Url,
            Headers,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "url" => Ok(GeneratedField::Url),
                            "headers" => Ok(GeneratedField::Headers),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = HttpMcp;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.HttpMcp")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<HttpMcp, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut url__ = None;
                let mut headers__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Url => {
                            if url__.is_some() {
                                return Err(serde::de::Error::duplicate_field("url"));
                            }
                            url__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Headers => {
                            if headers__.is_some() {
                                return Err(serde::de::Error::duplicate_field("headers"));
                            }
                            headers__ = Some(
                                map_.next_value::<std::collections::HashMap<_, _>>()?
                            );
                        }
                    }
                }
                Ok(HttpMcp {
                    url: url__.unwrap_or_default(),
                    headers: headers__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.HttpMcp", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ImageRef {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.artifact_id.is_empty() {
            len += 1;
        }
        if !self.mime_type.is_empty() {
            len += 1;
        }
        if !self.download_url.is_empty() {
            len += 1;
        }
        if !self.inline_bytes.is_empty() {
            len += 1;
        }
        if self.width != 0 {
            len += 1;
        }
        if self.height != 0 {
            len += 1;
        }
        if !self.filename.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.ImageRef", len)?;
        if !self.artifact_id.is_empty() {
            struct_ser.serialize_field("artifactId", &self.artifact_id)?;
        }
        if !self.mime_type.is_empty() {
            struct_ser.serialize_field("mimeType", &self.mime_type)?;
        }
        if !self.download_url.is_empty() {
            struct_ser.serialize_field("downloadUrl", &self.download_url)?;
        }
        if !self.inline_bytes.is_empty() {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("inlineBytes", pbjson::private::base64::encode(&self.inline_bytes).as_str())?;
        }
        if self.width != 0 {
            struct_ser.serialize_field("width", &self.width)?;
        }
        if self.height != 0 {
            struct_ser.serialize_field("height", &self.height)?;
        }
        if !self.filename.is_empty() {
            struct_ser.serialize_field("filename", &self.filename)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ImageRef {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "artifact_id",
            "artifactId",
            "mime_type",
            "mimeType",
            "download_url",
            "downloadUrl",
            "inline_bytes",
            "inlineBytes",
            "width",
            "height",
            "filename",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            ArtifactId,
            MimeType,
            DownloadUrl,
            InlineBytes,
            Width,
            Height,
            Filename,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "artifactId" | "artifact_id" => Ok(GeneratedField::ArtifactId),
                            "mimeType" | "mime_type" => Ok(GeneratedField::MimeType),
                            "downloadUrl" | "download_url" => Ok(GeneratedField::DownloadUrl),
                            "inlineBytes" | "inline_bytes" => Ok(GeneratedField::InlineBytes),
                            "width" => Ok(GeneratedField::Width),
                            "height" => Ok(GeneratedField::Height),
                            "filename" => Ok(GeneratedField::Filename),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ImageRef;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ImageRef")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ImageRef, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut artifact_id__ = None;
                let mut mime_type__ = None;
                let mut download_url__ = None;
                let mut inline_bytes__ = None;
                let mut width__ = None;
                let mut height__ = None;
                let mut filename__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::ArtifactId => {
                            if artifact_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("artifactId"));
                            }
                            artifact_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::MimeType => {
                            if mime_type__.is_some() {
                                return Err(serde::de::Error::duplicate_field("mimeType"));
                            }
                            mime_type__ = Some(map_.next_value()?);
                        }
                        GeneratedField::DownloadUrl => {
                            if download_url__.is_some() {
                                return Err(serde::de::Error::duplicate_field("downloadUrl"));
                            }
                            download_url__ = Some(map_.next_value()?);
                        }
                        GeneratedField::InlineBytes => {
                            if inline_bytes__.is_some() {
                                return Err(serde::de::Error::duplicate_field("inlineBytes"));
                            }
                            inline_bytes__ = 
                                Some(map_.next_value::<::pbjson::private::BytesDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::Width => {
                            if width__.is_some() {
                                return Err(serde::de::Error::duplicate_field("width"));
                            }
                            width__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::Height => {
                            if height__.is_some() {
                                return Err(serde::de::Error::duplicate_field("height"));
                            }
                            height__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::Filename => {
                            if filename__.is_some() {
                                return Err(serde::de::Error::duplicate_field("filename"));
                            }
                            filename__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(ImageRef {
                    artifact_id: artifact_id__.unwrap_or_default(),
                    mime_type: mime_type__.unwrap_or_default(),
                    download_url: download_url__.unwrap_or_default(),
                    inline_bytes: inline_bytes__.unwrap_or_default(),
                    width: width__.unwrap_or_default(),
                    height: height__.unwrap_or_default(),
                    filename: filename__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ImageRef", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for InterruptDecision {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let variant = match self {
            Self::Unspecified => "INTERRUPT_DECISION_UNSPECIFIED",
            Self::AllowOnce => "INTERRUPT_DECISION_ALLOW_ONCE",
            Self::AllowAlways => "INTERRUPT_DECISION_ALLOW_ALWAYS",
            Self::AllowPrefix => "INTERRUPT_DECISION_ALLOW_PREFIX",
            Self::Deny => "INTERRUPT_DECISION_DENY",
        };
        serializer.serialize_str(variant)
    }
}
impl<'de> serde::Deserialize<'de> for InterruptDecision {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "INTERRUPT_DECISION_UNSPECIFIED",
            "INTERRUPT_DECISION_ALLOW_ONCE",
            "INTERRUPT_DECISION_ALLOW_ALWAYS",
            "INTERRUPT_DECISION_ALLOW_PREFIX",
            "INTERRUPT_DECISION_DENY",
        ];

        struct GeneratedVisitor;

        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = InterruptDecision;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(formatter, "expected one of: {:?}", &FIELDS)
            }

            fn visit_i64<E>(self, v: i64) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                i32::try_from(v)
                    .ok()
                    .and_then(|x| x.try_into().ok())
                    .ok_or_else(|| {
                        serde::de::Error::invalid_value(serde::de::Unexpected::Signed(v), &self)
                    })
            }

            fn visit_u64<E>(self, v: u64) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                i32::try_from(v)
                    .ok()
                    .and_then(|x| x.try_into().ok())
                    .ok_or_else(|| {
                        serde::de::Error::invalid_value(serde::de::Unexpected::Unsigned(v), &self)
                    })
            }

            fn visit_str<E>(self, value: &str) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                match value {
                    "INTERRUPT_DECISION_UNSPECIFIED" => Ok(InterruptDecision::Unspecified),
                    "INTERRUPT_DECISION_ALLOW_ONCE" => Ok(InterruptDecision::AllowOnce),
                    "INTERRUPT_DECISION_ALLOW_ALWAYS" => Ok(InterruptDecision::AllowAlways),
                    "INTERRUPT_DECISION_ALLOW_PREFIX" => Ok(InterruptDecision::AllowPrefix),
                    "INTERRUPT_DECISION_DENY" => Ok(InterruptDecision::Deny),
                    _ => Err(serde::de::Error::unknown_variant(value, FIELDS)),
                }
            }
        }
        deserializer.deserialize_any(GeneratedVisitor)
    }
}
impl serde::Serialize for InterruptKind {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let variant = match self {
            Self::Unspecified => "INTERRUPT_KIND_UNSPECIFIED",
            Self::ToolApproval => "INTERRUPT_KIND_TOOL_APPROVAL",
            Self::PlanReview => "INTERRUPT_KIND_PLAN_REVIEW",
            Self::BrowserTakeover => "INTERRUPT_KIND_BROWSER_TAKEOVER",
        };
        serializer.serialize_str(variant)
    }
}
impl<'de> serde::Deserialize<'de> for InterruptKind {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "INTERRUPT_KIND_UNSPECIFIED",
            "INTERRUPT_KIND_TOOL_APPROVAL",
            "INTERRUPT_KIND_PLAN_REVIEW",
            "INTERRUPT_KIND_BROWSER_TAKEOVER",
        ];

        struct GeneratedVisitor;

        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = InterruptKind;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(formatter, "expected one of: {:?}", &FIELDS)
            }

            fn visit_i64<E>(self, v: i64) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                i32::try_from(v)
                    .ok()
                    .and_then(|x| x.try_into().ok())
                    .ok_or_else(|| {
                        serde::de::Error::invalid_value(serde::de::Unexpected::Signed(v), &self)
                    })
            }

            fn visit_u64<E>(self, v: u64) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                i32::try_from(v)
                    .ok()
                    .and_then(|x| x.try_into().ok())
                    .ok_or_else(|| {
                        serde::de::Error::invalid_value(serde::de::Unexpected::Unsigned(v), &self)
                    })
            }

            fn visit_str<E>(self, value: &str) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                match value {
                    "INTERRUPT_KIND_UNSPECIFIED" => Ok(InterruptKind::Unspecified),
                    "INTERRUPT_KIND_TOOL_APPROVAL" => Ok(InterruptKind::ToolApproval),
                    "INTERRUPT_KIND_PLAN_REVIEW" => Ok(InterruptKind::PlanReview),
                    "INTERRUPT_KIND_BROWSER_TAKEOVER" => Ok(InterruptKind::BrowserTakeover),
                    _ => Err(serde::de::Error::unknown_variant(value, FIELDS)),
                }
            }
        }
        deserializer.deserialize_any(GeneratedVisitor)
    }
}
impl serde::Serialize for InterruptRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.interrupt_id.is_empty() {
            len += 1;
        }
        if !self.run_id.is_empty() {
            len += 1;
        }
        if !self.session_id.is_empty() {
            len += 1;
        }
        if self.kind != 0 {
            len += 1;
        }
        if !self.agent_name.is_empty() {
            len += 1;
        }
        if !self.tool_name.is_empty() {
            len += 1;
        }
        if !self.input_json.is_empty() {
            len += 1;
        }
        if !self.reason.is_empty() {
            len += 1;
        }
        if !self.suggested_prefix.is_empty() {
            len += 1;
        }
        if self.created_at_unix_ms != 0 {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.InterruptRequest", len)?;
        if !self.interrupt_id.is_empty() {
            struct_ser.serialize_field("interruptId", &self.interrupt_id)?;
        }
        if !self.run_id.is_empty() {
            struct_ser.serialize_field("runId", &self.run_id)?;
        }
        if !self.session_id.is_empty() {
            struct_ser.serialize_field("sessionId", &self.session_id)?;
        }
        if self.kind != 0 {
            let v = InterruptKind::try_from(self.kind)
                .map_err(|_| serde::ser::Error::custom(format!("Invalid variant {}", self.kind)))?;
            struct_ser.serialize_field("kind", &v)?;
        }
        if !self.agent_name.is_empty() {
            struct_ser.serialize_field("agentName", &self.agent_name)?;
        }
        if !self.tool_name.is_empty() {
            struct_ser.serialize_field("toolName", &self.tool_name)?;
        }
        if !self.input_json.is_empty() {
            struct_ser.serialize_field("inputJson", &self.input_json)?;
        }
        if !self.reason.is_empty() {
            struct_ser.serialize_field("reason", &self.reason)?;
        }
        if !self.suggested_prefix.is_empty() {
            struct_ser.serialize_field("suggestedPrefix", &self.suggested_prefix)?;
        }
        if self.created_at_unix_ms != 0 {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("createdAtUnixMs", ToString::to_string(&self.created_at_unix_ms).as_str())?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for InterruptRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "interrupt_id",
            "interruptId",
            "run_id",
            "runId",
            "session_id",
            "sessionId",
            "kind",
            "agent_name",
            "agentName",
            "tool_name",
            "toolName",
            "input_json",
            "inputJson",
            "reason",
            "suggested_prefix",
            "suggestedPrefix",
            "created_at_unix_ms",
            "createdAtUnixMs",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            InterruptId,
            RunId,
            SessionId,
            Kind,
            AgentName,
            ToolName,
            InputJson,
            Reason,
            SuggestedPrefix,
            CreatedAtUnixMs,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "interruptId" | "interrupt_id" => Ok(GeneratedField::InterruptId),
                            "runId" | "run_id" => Ok(GeneratedField::RunId),
                            "sessionId" | "session_id" => Ok(GeneratedField::SessionId),
                            "kind" => Ok(GeneratedField::Kind),
                            "agentName" | "agent_name" => Ok(GeneratedField::AgentName),
                            "toolName" | "tool_name" => Ok(GeneratedField::ToolName),
                            "inputJson" | "input_json" => Ok(GeneratedField::InputJson),
                            "reason" => Ok(GeneratedField::Reason),
                            "suggestedPrefix" | "suggested_prefix" => Ok(GeneratedField::SuggestedPrefix),
                            "createdAtUnixMs" | "created_at_unix_ms" => Ok(GeneratedField::CreatedAtUnixMs),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = InterruptRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.InterruptRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<InterruptRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut interrupt_id__ = None;
                let mut run_id__ = None;
                let mut session_id__ = None;
                let mut kind__ = None;
                let mut agent_name__ = None;
                let mut tool_name__ = None;
                let mut input_json__ = None;
                let mut reason__ = None;
                let mut suggested_prefix__ = None;
                let mut created_at_unix_ms__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::InterruptId => {
                            if interrupt_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("interruptId"));
                            }
                            interrupt_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::RunId => {
                            if run_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("runId"));
                            }
                            run_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::SessionId => {
                            if session_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("sessionId"));
                            }
                            session_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Kind => {
                            if kind__.is_some() {
                                return Err(serde::de::Error::duplicate_field("kind"));
                            }
                            kind__ = Some(map_.next_value::<InterruptKind>()? as i32);
                        }
                        GeneratedField::AgentName => {
                            if agent_name__.is_some() {
                                return Err(serde::de::Error::duplicate_field("agentName"));
                            }
                            agent_name__ = Some(map_.next_value()?);
                        }
                        GeneratedField::ToolName => {
                            if tool_name__.is_some() {
                                return Err(serde::de::Error::duplicate_field("toolName"));
                            }
                            tool_name__ = Some(map_.next_value()?);
                        }
                        GeneratedField::InputJson => {
                            if input_json__.is_some() {
                                return Err(serde::de::Error::duplicate_field("inputJson"));
                            }
                            input_json__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Reason => {
                            if reason__.is_some() {
                                return Err(serde::de::Error::duplicate_field("reason"));
                            }
                            reason__ = Some(map_.next_value()?);
                        }
                        GeneratedField::SuggestedPrefix => {
                            if suggested_prefix__.is_some() {
                                return Err(serde::de::Error::duplicate_field("suggestedPrefix"));
                            }
                            suggested_prefix__ = Some(map_.next_value()?);
                        }
                        GeneratedField::CreatedAtUnixMs => {
                            if created_at_unix_ms__.is_some() {
                                return Err(serde::de::Error::duplicate_field("createdAtUnixMs"));
                            }
                            created_at_unix_ms__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                    }
                }
                Ok(InterruptRequest {
                    interrupt_id: interrupt_id__.unwrap_or_default(),
                    run_id: run_id__.unwrap_or_default(),
                    session_id: session_id__.unwrap_or_default(),
                    kind: kind__.unwrap_or_default(),
                    agent_name: agent_name__.unwrap_or_default(),
                    tool_name: tool_name__.unwrap_or_default(),
                    input_json: input_json__.unwrap_or_default(),
                    reason: reason__.unwrap_or_default(),
                    suggested_prefix: suggested_prefix__.unwrap_or_default(),
                    created_at_unix_ms: created_at_unix_ms__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.InterruptRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for InterruptResolution {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.interrupt_id.is_empty() {
            len += 1;
        }
        if !self.run_id.is_empty() {
            len += 1;
        }
        if self.decision != 0 {
            len += 1;
        }
        if !self.allowed_prefix.is_empty() {
            len += 1;
        }
        if !self.feedback.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.InterruptResolution", len)?;
        if !self.interrupt_id.is_empty() {
            struct_ser.serialize_field("interruptId", &self.interrupt_id)?;
        }
        if !self.run_id.is_empty() {
            struct_ser.serialize_field("runId", &self.run_id)?;
        }
        if self.decision != 0 {
            let v = InterruptDecision::try_from(self.decision)
                .map_err(|_| serde::ser::Error::custom(format!("Invalid variant {}", self.decision)))?;
            struct_ser.serialize_field("decision", &v)?;
        }
        if !self.allowed_prefix.is_empty() {
            struct_ser.serialize_field("allowedPrefix", &self.allowed_prefix)?;
        }
        if !self.feedback.is_empty() {
            struct_ser.serialize_field("feedback", &self.feedback)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for InterruptResolution {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "interrupt_id",
            "interruptId",
            "run_id",
            "runId",
            "decision",
            "allowed_prefix",
            "allowedPrefix",
            "feedback",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            InterruptId,
            RunId,
            Decision,
            AllowedPrefix,
            Feedback,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "interruptId" | "interrupt_id" => Ok(GeneratedField::InterruptId),
                            "runId" | "run_id" => Ok(GeneratedField::RunId),
                            "decision" => Ok(GeneratedField::Decision),
                            "allowedPrefix" | "allowed_prefix" => Ok(GeneratedField::AllowedPrefix),
                            "feedback" => Ok(GeneratedField::Feedback),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = InterruptResolution;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.InterruptResolution")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<InterruptResolution, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut interrupt_id__ = None;
                let mut run_id__ = None;
                let mut decision__ = None;
                let mut allowed_prefix__ = None;
                let mut feedback__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::InterruptId => {
                            if interrupt_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("interruptId"));
                            }
                            interrupt_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::RunId => {
                            if run_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("runId"));
                            }
                            run_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Decision => {
                            if decision__.is_some() {
                                return Err(serde::de::Error::duplicate_field("decision"));
                            }
                            decision__ = Some(map_.next_value::<InterruptDecision>()? as i32);
                        }
                        GeneratedField::AllowedPrefix => {
                            if allowed_prefix__.is_some() {
                                return Err(serde::de::Error::duplicate_field("allowedPrefix"));
                            }
                            allowed_prefix__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Feedback => {
                            if feedback__.is_some() {
                                return Err(serde::de::Error::duplicate_field("feedback"));
                            }
                            feedback__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(InterruptResolution {
                    interrupt_id: interrupt_id__.unwrap_or_default(),
                    run_id: run_id__.unwrap_or_default(),
                    decision: decision__.unwrap_or_default(),
                    allowed_prefix: allowed_prefix__.unwrap_or_default(),
                    feedback: feedback__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.InterruptResolution", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for K8sClusterConfig {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.id.is_empty() {
            len += 1;
        }
        if !self.name.is_empty() {
            len += 1;
        }
        if !self.namespace.is_empty() {
            len += 1;
        }
        if !self.registry_url.is_empty() {
            len += 1;
        }
        if !self.runtime_base_image.is_empty() {
            len += 1;
        }
        if self.has_kubeconfig {
            len += 1;
        }
        if self.updated_at_unix_ms != 0 {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.K8sClusterConfig", len)?;
        if !self.id.is_empty() {
            struct_ser.serialize_field("id", &self.id)?;
        }
        if !self.name.is_empty() {
            struct_ser.serialize_field("name", &self.name)?;
        }
        if !self.namespace.is_empty() {
            struct_ser.serialize_field("namespace", &self.namespace)?;
        }
        if !self.registry_url.is_empty() {
            struct_ser.serialize_field("registryUrl", &self.registry_url)?;
        }
        if !self.runtime_base_image.is_empty() {
            struct_ser.serialize_field("runtimeBaseImage", &self.runtime_base_image)?;
        }
        if self.has_kubeconfig {
            struct_ser.serialize_field("hasKubeconfig", &self.has_kubeconfig)?;
        }
        if self.updated_at_unix_ms != 0 {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("updatedAtUnixMs", ToString::to_string(&self.updated_at_unix_ms).as_str())?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for K8sClusterConfig {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "id",
            "name",
            "namespace",
            "registry_url",
            "registryUrl",
            "runtime_base_image",
            "runtimeBaseImage",
            "has_kubeconfig",
            "hasKubeconfig",
            "updated_at_unix_ms",
            "updatedAtUnixMs",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Id,
            Name,
            Namespace,
            RegistryUrl,
            RuntimeBaseImage,
            HasKubeconfig,
            UpdatedAtUnixMs,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "id" => Ok(GeneratedField::Id),
                            "name" => Ok(GeneratedField::Name),
                            "namespace" => Ok(GeneratedField::Namespace),
                            "registryUrl" | "registry_url" => Ok(GeneratedField::RegistryUrl),
                            "runtimeBaseImage" | "runtime_base_image" => Ok(GeneratedField::RuntimeBaseImage),
                            "hasKubeconfig" | "has_kubeconfig" => Ok(GeneratedField::HasKubeconfig),
                            "updatedAtUnixMs" | "updated_at_unix_ms" => Ok(GeneratedField::UpdatedAtUnixMs),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = K8sClusterConfig;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.K8sClusterConfig")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<K8sClusterConfig, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut id__ = None;
                let mut name__ = None;
                let mut namespace__ = None;
                let mut registry_url__ = None;
                let mut runtime_base_image__ = None;
                let mut has_kubeconfig__ = None;
                let mut updated_at_unix_ms__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Id => {
                            if id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("id"));
                            }
                            id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Name => {
                            if name__.is_some() {
                                return Err(serde::de::Error::duplicate_field("name"));
                            }
                            name__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Namespace => {
                            if namespace__.is_some() {
                                return Err(serde::de::Error::duplicate_field("namespace"));
                            }
                            namespace__ = Some(map_.next_value()?);
                        }
                        GeneratedField::RegistryUrl => {
                            if registry_url__.is_some() {
                                return Err(serde::de::Error::duplicate_field("registryUrl"));
                            }
                            registry_url__ = Some(map_.next_value()?);
                        }
                        GeneratedField::RuntimeBaseImage => {
                            if runtime_base_image__.is_some() {
                                return Err(serde::de::Error::duplicate_field("runtimeBaseImage"));
                            }
                            runtime_base_image__ = Some(map_.next_value()?);
                        }
                        GeneratedField::HasKubeconfig => {
                            if has_kubeconfig__.is_some() {
                                return Err(serde::de::Error::duplicate_field("hasKubeconfig"));
                            }
                            has_kubeconfig__ = Some(map_.next_value()?);
                        }
                        GeneratedField::UpdatedAtUnixMs => {
                            if updated_at_unix_ms__.is_some() {
                                return Err(serde::de::Error::duplicate_field("updatedAtUnixMs"));
                            }
                            updated_at_unix_ms__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                    }
                }
                Ok(K8sClusterConfig {
                    id: id__.unwrap_or_default(),
                    name: name__.unwrap_or_default(),
                    namespace: namespace__.unwrap_or_default(),
                    registry_url: registry_url__.unwrap_or_default(),
                    runtime_base_image: runtime_base_image__.unwrap_or_default(),
                    has_kubeconfig: has_kubeconfig__.unwrap_or_default(),
                    updated_at_unix_ms: updated_at_unix_ms__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.K8sClusterConfig", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ListEnvTemplatesRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.cluster_id.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.ListEnvTemplatesRequest", len)?;
        if !self.cluster_id.is_empty() {
            struct_ser.serialize_field("clusterId", &self.cluster_id)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ListEnvTemplatesRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "cluster_id",
            "clusterId",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            ClusterId,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "clusterId" | "cluster_id" => Ok(GeneratedField::ClusterId),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ListEnvTemplatesRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ListEnvTemplatesRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ListEnvTemplatesRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut cluster_id__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::ClusterId => {
                            if cluster_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("clusterId"));
                            }
                            cluster_id__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(ListEnvTemplatesRequest {
                    cluster_id: cluster_id__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ListEnvTemplatesRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ListEnvTemplatesResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.templates.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.ListEnvTemplatesResponse", len)?;
        if !self.templates.is_empty() {
            struct_ser.serialize_field("templates", &self.templates)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ListEnvTemplatesResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "templates",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Templates,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "templates" => Ok(GeneratedField::Templates),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ListEnvTemplatesResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ListEnvTemplatesResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ListEnvTemplatesResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut templates__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Templates => {
                            if templates__.is_some() {
                                return Err(serde::de::Error::duplicate_field("templates"));
                            }
                            templates__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(ListEnvTemplatesResponse {
                    templates: templates__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ListEnvTemplatesResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ListK8sClustersRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let len = 0;
        let struct_ser = serializer.serialize_struct("harness.v1.ListK8sClustersRequest", len)?;
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ListK8sClustersRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                            Err(serde::de::Error::unknown_field(value, FIELDS))
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ListK8sClustersRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ListK8sClustersRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ListK8sClustersRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                while map_.next_key::<GeneratedField>()?.is_some() {
                    let _ = map_.next_value::<serde::de::IgnoredAny>()?;
                }
                Ok(ListK8sClustersRequest {
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ListK8sClustersRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ListK8sClustersResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.clusters.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.ListK8sClustersResponse", len)?;
        if !self.clusters.is_empty() {
            struct_ser.serialize_field("clusters", &self.clusters)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ListK8sClustersResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "clusters",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Clusters,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "clusters" => Ok(GeneratedField::Clusters),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ListK8sClustersResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ListK8sClustersResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ListK8sClustersResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut clusters__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Clusters => {
                            if clusters__.is_some() {
                                return Err(serde::de::Error::duplicate_field("clusters"));
                            }
                            clusters__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(ListK8sClustersResponse {
                    clusters: clusters__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ListK8sClustersResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ListMcpServersRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let len = 0;
        let struct_ser = serializer.serialize_struct("harness.v1.ListMcpServersRequest", len)?;
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ListMcpServersRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                            Err(serde::de::Error::unknown_field(value, FIELDS))
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ListMcpServersRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ListMcpServersRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ListMcpServersRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                while map_.next_key::<GeneratedField>()?.is_some() {
                    let _ = map_.next_value::<serde::de::IgnoredAny>()?;
                }
                Ok(ListMcpServersRequest {
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ListMcpServersRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ListMcpServersResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.mcp_servers.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.ListMcpServersResponse", len)?;
        if !self.mcp_servers.is_empty() {
            struct_ser.serialize_field("mcpServers", &self.mcp_servers)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ListMcpServersResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "mcp_servers",
            "mcpServers",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            McpServers,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "mcpServers" | "mcp_servers" => Ok(GeneratedField::McpServers),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ListMcpServersResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ListMcpServersResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ListMcpServersResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut mcp_servers__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::McpServers => {
                            if mcp_servers__.is_some() {
                                return Err(serde::de::Error::duplicate_field("mcpServers"));
                            }
                            mcp_servers__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(ListMcpServersResponse {
                    mcp_servers: mcp_servers__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ListMcpServersResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ListMemoriesRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.project_id.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.ListMemoriesRequest", len)?;
        if !self.project_id.is_empty() {
            struct_ser.serialize_field("projectId", &self.project_id)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ListMemoriesRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "project_id",
            "projectId",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            ProjectId,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "projectId" | "project_id" => Ok(GeneratedField::ProjectId),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ListMemoriesRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ListMemoriesRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ListMemoriesRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut project_id__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::ProjectId => {
                            if project_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("projectId"));
                            }
                            project_id__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(ListMemoriesRequest {
                    project_id: project_id__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ListMemoriesRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ListMemoriesResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.memories.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.ListMemoriesResponse", len)?;
        if !self.memories.is_empty() {
            struct_ser.serialize_field("memories", &self.memories)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ListMemoriesResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "memories",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Memories,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "memories" => Ok(GeneratedField::Memories),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ListMemoriesResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ListMemoriesResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ListMemoriesResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut memories__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Memories => {
                            if memories__.is_some() {
                                return Err(serde::de::Error::duplicate_field("memories"));
                            }
                            memories__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(ListMemoriesResponse {
                    memories: memories__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ListMemoriesResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ListModelProfilesRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let len = 0;
        let struct_ser = serializer.serialize_struct("harness.v1.ListModelProfilesRequest", len)?;
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ListModelProfilesRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                            Err(serde::de::Error::unknown_field(value, FIELDS))
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ListModelProfilesRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ListModelProfilesRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ListModelProfilesRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                while map_.next_key::<GeneratedField>()?.is_some() {
                    let _ = map_.next_value::<serde::de::IgnoredAny>()?;
                }
                Ok(ListModelProfilesRequest {
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ListModelProfilesRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ListModelProfilesResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.profiles.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.ListModelProfilesResponse", len)?;
        if !self.profiles.is_empty() {
            struct_ser.serialize_field("profiles", &self.profiles)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ListModelProfilesResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "profiles",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Profiles,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "profiles" => Ok(GeneratedField::Profiles),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ListModelProfilesResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ListModelProfilesResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ListModelProfilesResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut profiles__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Profiles => {
                            if profiles__.is_some() {
                                return Err(serde::de::Error::duplicate_field("profiles"));
                            }
                            profiles__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(ListModelProfilesResponse {
                    profiles: profiles__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ListModelProfilesResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ListProjectsRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let len = 0;
        let struct_ser = serializer.serialize_struct("harness.v1.ListProjectsRequest", len)?;
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ListProjectsRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                            Err(serde::de::Error::unknown_field(value, FIELDS))
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ListProjectsRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ListProjectsRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ListProjectsRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                while map_.next_key::<GeneratedField>()?.is_some() {
                    let _ = map_.next_value::<serde::de::IgnoredAny>()?;
                }
                Ok(ListProjectsRequest {
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ListProjectsRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ListProjectsResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.projects.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.ListProjectsResponse", len)?;
        if !self.projects.is_empty() {
            struct_ser.serialize_field("projects", &self.projects)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ListProjectsResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "projects",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Projects,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "projects" => Ok(GeneratedField::Projects),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ListProjectsResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ListProjectsResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ListProjectsResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut projects__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Projects => {
                            if projects__.is_some() {
                                return Err(serde::de::Error::duplicate_field("projects"));
                            }
                            projects__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(ListProjectsResponse {
                    projects: projects__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ListProjectsResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ListProviderModelsRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.source.is_some() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.ListProviderModelsRequest", len)?;
        if let Some(v) = self.source.as_ref() {
            match v {
                list_provider_models_request::Source::ProfileId(v) => {
                    struct_ser.serialize_field("profileId", v)?;
                }
                list_provider_models_request::Source::Preview(v) => {
                    struct_ser.serialize_field("preview", v)?;
                }
            }
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ListProviderModelsRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "profile_id",
            "profileId",
            "preview",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            ProfileId,
            Preview,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "profileId" | "profile_id" => Ok(GeneratedField::ProfileId),
                            "preview" => Ok(GeneratedField::Preview),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ListProviderModelsRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ListProviderModelsRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ListProviderModelsRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut source__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::ProfileId => {
                            if source__.is_some() {
                                return Err(serde::de::Error::duplicate_field("profileId"));
                            }
                            source__ = map_.next_value::<::std::option::Option<_>>()?.map(list_provider_models_request::Source::ProfileId);
                        }
                        GeneratedField::Preview => {
                            if source__.is_some() {
                                return Err(serde::de::Error::duplicate_field("preview"));
                            }
                            source__ = map_.next_value::<::std::option::Option<_>>()?.map(list_provider_models_request::Source::Preview)
;
                        }
                    }
                }
                Ok(ListProviderModelsRequest {
                    source: source__,
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ListProviderModelsRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ListProviderModelsResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.models.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.ListProviderModelsResponse", len)?;
        if !self.models.is_empty() {
            struct_ser.serialize_field("models", &self.models)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ListProviderModelsResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "models",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Models,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "models" => Ok(GeneratedField::Models),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ListProviderModelsResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ListProviderModelsResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ListProviderModelsResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut models__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Models => {
                            if models__.is_some() {
                                return Err(serde::de::Error::duplicate_field("models"));
                            }
                            models__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(ListProviderModelsResponse {
                    models: models__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ListProviderModelsResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ListRunsRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.session_id.is_empty() {
            len += 1;
        }
        if self.limit != 0 {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.ListRunsRequest", len)?;
        if !self.session_id.is_empty() {
            struct_ser.serialize_field("sessionId", &self.session_id)?;
        }
        if self.limit != 0 {
            struct_ser.serialize_field("limit", &self.limit)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ListRunsRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "session_id",
            "sessionId",
            "limit",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            SessionId,
            Limit,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "sessionId" | "session_id" => Ok(GeneratedField::SessionId),
                            "limit" => Ok(GeneratedField::Limit),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ListRunsRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ListRunsRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ListRunsRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut session_id__ = None;
                let mut limit__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::SessionId => {
                            if session_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("sessionId"));
                            }
                            session_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Limit => {
                            if limit__.is_some() {
                                return Err(serde::de::Error::duplicate_field("limit"));
                            }
                            limit__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                    }
                }
                Ok(ListRunsRequest {
                    session_id: session_id__.unwrap_or_default(),
                    limit: limit__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ListRunsRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ListRunsResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.runs.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.ListRunsResponse", len)?;
        if !self.runs.is_empty() {
            struct_ser.serialize_field("runs", &self.runs)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ListRunsResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "runs",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Runs,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "runs" => Ok(GeneratedField::Runs),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ListRunsResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ListRunsResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ListRunsResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut runs__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Runs => {
                            if runs__.is_some() {
                                return Err(serde::de::Error::duplicate_field("runs"));
                            }
                            runs__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(ListRunsResponse {
                    runs: runs__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ListRunsResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ListSessionsRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.project_id.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.ListSessionsRequest", len)?;
        if !self.project_id.is_empty() {
            struct_ser.serialize_field("projectId", &self.project_id)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ListSessionsRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "project_id",
            "projectId",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            ProjectId,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "projectId" | "project_id" => Ok(GeneratedField::ProjectId),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ListSessionsRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ListSessionsRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ListSessionsRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut project_id__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::ProjectId => {
                            if project_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("projectId"));
                            }
                            project_id__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(ListSessionsRequest {
                    project_id: project_id__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ListSessionsRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ListSessionsResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.sessions.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.ListSessionsResponse", len)?;
        if !self.sessions.is_empty() {
            struct_ser.serialize_field("sessions", &self.sessions)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ListSessionsResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "sessions",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Sessions,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "sessions" => Ok(GeneratedField::Sessions),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ListSessionsResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ListSessionsResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ListSessionsResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut sessions__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Sessions => {
                            if sessions__.is_some() {
                                return Err(serde::de::Error::duplicate_field("sessions"));
                            }
                            sessions__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(ListSessionsResponse {
                    sessions: sessions__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ListSessionsResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ListSkillsRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.project_id.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.ListSkillsRequest", len)?;
        if !self.project_id.is_empty() {
            struct_ser.serialize_field("projectId", &self.project_id)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ListSkillsRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "project_id",
            "projectId",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            ProjectId,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "projectId" | "project_id" => Ok(GeneratedField::ProjectId),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ListSkillsRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ListSkillsRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ListSkillsRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut project_id__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::ProjectId => {
                            if project_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("projectId"));
                            }
                            project_id__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(ListSkillsRequest {
                    project_id: project_id__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ListSkillsRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ListSkillsResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.skills.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.ListSkillsResponse", len)?;
        if !self.skills.is_empty() {
            struct_ser.serialize_field("skills", &self.skills)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ListSkillsResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "skills",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Skills,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "skills" => Ok(GeneratedField::Skills),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ListSkillsResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ListSkillsResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ListSkillsResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut skills__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Skills => {
                            if skills__.is_some() {
                                return Err(serde::de::Error::duplicate_field("skills"));
                            }
                            skills__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(ListSkillsResponse {
                    skills: skills__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ListSkillsResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ListSshHostsRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let len = 0;
        let struct_ser = serializer.serialize_struct("harness.v1.ListSshHostsRequest", len)?;
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ListSshHostsRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                            Err(serde::de::Error::unknown_field(value, FIELDS))
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ListSshHostsRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ListSshHostsRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ListSshHostsRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                while map_.next_key::<GeneratedField>()?.is_some() {
                    let _ = map_.next_value::<serde::de::IgnoredAny>()?;
                }
                Ok(ListSshHostsRequest {
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ListSshHostsRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ListSshHostsResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.hosts.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.ListSshHostsResponse", len)?;
        if !self.hosts.is_empty() {
            struct_ser.serialize_field("hosts", &self.hosts)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ListSshHostsResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "hosts",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Hosts,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "hosts" => Ok(GeneratedField::Hosts),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ListSshHostsResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ListSshHostsResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ListSshHostsResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut hosts__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Hosts => {
                            if hosts__.is_some() {
                                return Err(serde::de::Error::duplicate_field("hosts"));
                            }
                            hosts__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(ListSshHostsResponse {
                    hosts: hosts__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ListSshHostsResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ListWorkersRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let len = 0;
        let struct_ser = serializer.serialize_struct("harness.v1.ListWorkersRequest", len)?;
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ListWorkersRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                            Err(serde::de::Error::unknown_field(value, FIELDS))
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ListWorkersRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ListWorkersRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ListWorkersRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                while map_.next_key::<GeneratedField>()?.is_some() {
                    let _ = map_.next_value::<serde::de::IgnoredAny>()?;
                }
                Ok(ListWorkersRequest {
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ListWorkersRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ListWorkersResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.workers.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.ListWorkersResponse", len)?;
        if !self.workers.is_empty() {
            struct_ser.serialize_field("workers", &self.workers)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ListWorkersResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "workers",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Workers,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "workers" => Ok(GeneratedField::Workers),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ListWorkersResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ListWorkersResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ListWorkersResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut workers__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Workers => {
                            if workers__.is_some() {
                                return Err(serde::de::Error::duplicate_field("workers"));
                            }
                            workers__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(ListWorkersResponse {
                    workers: workers__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ListWorkersResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for McpDiscovery {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.servers.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.McpDiscovery", len)?;
        if !self.servers.is_empty() {
            struct_ser.serialize_field("servers", &self.servers)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for McpDiscovery {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "servers",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Servers,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "servers" => Ok(GeneratedField::Servers),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = McpDiscovery;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.McpDiscovery")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<McpDiscovery, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut servers__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Servers => {
                            if servers__.is_some() {
                                return Err(serde::de::Error::duplicate_field("servers"));
                            }
                            servers__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(McpDiscovery {
                    servers: servers__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.McpDiscovery", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for McpServerSpec {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.id.is_empty() {
            len += 1;
        }
        if !self.name.is_empty() {
            len += 1;
        }
        if self.enabled_by_default {
            len += 1;
        }
        if self.transport.is_some() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.McpServerSpec", len)?;
        if !self.id.is_empty() {
            struct_ser.serialize_field("id", &self.id)?;
        }
        if !self.name.is_empty() {
            struct_ser.serialize_field("name", &self.name)?;
        }
        if self.enabled_by_default {
            struct_ser.serialize_field("enabledByDefault", &self.enabled_by_default)?;
        }
        if let Some(v) = self.transport.as_ref() {
            match v {
                mcp_server_spec::Transport::Stdio(v) => {
                    struct_ser.serialize_field("stdio", v)?;
                }
                mcp_server_spec::Transport::Http(v) => {
                    struct_ser.serialize_field("http", v)?;
                }
            }
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for McpServerSpec {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "id",
            "name",
            "enabled_by_default",
            "enabledByDefault",
            "stdio",
            "http",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Id,
            Name,
            EnabledByDefault,
            Stdio,
            Http,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "id" => Ok(GeneratedField::Id),
                            "name" => Ok(GeneratedField::Name),
                            "enabledByDefault" | "enabled_by_default" => Ok(GeneratedField::EnabledByDefault),
                            "stdio" => Ok(GeneratedField::Stdio),
                            "http" => Ok(GeneratedField::Http),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = McpServerSpec;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.McpServerSpec")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<McpServerSpec, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut id__ = None;
                let mut name__ = None;
                let mut enabled_by_default__ = None;
                let mut transport__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Id => {
                            if id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("id"));
                            }
                            id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Name => {
                            if name__.is_some() {
                                return Err(serde::de::Error::duplicate_field("name"));
                            }
                            name__ = Some(map_.next_value()?);
                        }
                        GeneratedField::EnabledByDefault => {
                            if enabled_by_default__.is_some() {
                                return Err(serde::de::Error::duplicate_field("enabledByDefault"));
                            }
                            enabled_by_default__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Stdio => {
                            if transport__.is_some() {
                                return Err(serde::de::Error::duplicate_field("stdio"));
                            }
                            transport__ = map_.next_value::<::std::option::Option<_>>()?.map(mcp_server_spec::Transport::Stdio)
;
                        }
                        GeneratedField::Http => {
                            if transport__.is_some() {
                                return Err(serde::de::Error::duplicate_field("http"));
                            }
                            transport__ = map_.next_value::<::std::option::Option<_>>()?.map(mcp_server_spec::Transport::Http)
;
                        }
                    }
                }
                Ok(McpServerSpec {
                    id: id__.unwrap_or_default(),
                    name: name__.unwrap_or_default(),
                    enabled_by_default: enabled_by_default__.unwrap_or_default(),
                    transport: transport__,
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.McpServerSpec", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for McpServerStatus {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.server_id.is_empty() {
            len += 1;
        }
        if !self.tools.is_empty() {
            len += 1;
        }
        if !self.error.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.McpServerStatus", len)?;
        if !self.server_id.is_empty() {
            struct_ser.serialize_field("serverId", &self.server_id)?;
        }
        if !self.tools.is_empty() {
            struct_ser.serialize_field("tools", &self.tools)?;
        }
        if !self.error.is_empty() {
            struct_ser.serialize_field("error", &self.error)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for McpServerStatus {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "server_id",
            "serverId",
            "tools",
            "error",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            ServerId,
            Tools,
            Error,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "serverId" | "server_id" => Ok(GeneratedField::ServerId),
                            "tools" => Ok(GeneratedField::Tools),
                            "error" => Ok(GeneratedField::Error),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = McpServerStatus;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.McpServerStatus")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<McpServerStatus, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut server_id__ = None;
                let mut tools__ = None;
                let mut error__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::ServerId => {
                            if server_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("serverId"));
                            }
                            server_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Tools => {
                            if tools__.is_some() {
                                return Err(serde::de::Error::duplicate_field("tools"));
                            }
                            tools__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Error => {
                            if error__.is_some() {
                                return Err(serde::de::Error::duplicate_field("error"));
                            }
                            error__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(McpServerStatus {
                    server_id: server_id__.unwrap_or_default(),
                    tools: tools__.unwrap_or_default(),
                    error: error__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.McpServerStatus", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for MemoryItem {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.slug.is_empty() {
            len += 1;
        }
        if !self.name.is_empty() {
            len += 1;
        }
        if !self.memory_type.is_empty() {
            len += 1;
        }
        if !self.description.is_empty() {
            len += 1;
        }
        if !self.body.is_empty() {
            len += 1;
        }
        if self.version != 0 {
            len += 1;
        }
        if self.updated_at_unix_ms != 0 {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.MemoryItem", len)?;
        if !self.slug.is_empty() {
            struct_ser.serialize_field("slug", &self.slug)?;
        }
        if !self.name.is_empty() {
            struct_ser.serialize_field("name", &self.name)?;
        }
        if !self.memory_type.is_empty() {
            struct_ser.serialize_field("memoryType", &self.memory_type)?;
        }
        if !self.description.is_empty() {
            struct_ser.serialize_field("description", &self.description)?;
        }
        if !self.body.is_empty() {
            struct_ser.serialize_field("body", &self.body)?;
        }
        if self.version != 0 {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("version", ToString::to_string(&self.version).as_str())?;
        }
        if self.updated_at_unix_ms != 0 {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("updatedAtUnixMs", ToString::to_string(&self.updated_at_unix_ms).as_str())?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for MemoryItem {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "slug",
            "name",
            "memory_type",
            "memoryType",
            "description",
            "body",
            "version",
            "updated_at_unix_ms",
            "updatedAtUnixMs",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Slug,
            Name,
            MemoryType,
            Description,
            Body,
            Version,
            UpdatedAtUnixMs,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "slug" => Ok(GeneratedField::Slug),
                            "name" => Ok(GeneratedField::Name),
                            "memoryType" | "memory_type" => Ok(GeneratedField::MemoryType),
                            "description" => Ok(GeneratedField::Description),
                            "body" => Ok(GeneratedField::Body),
                            "version" => Ok(GeneratedField::Version),
                            "updatedAtUnixMs" | "updated_at_unix_ms" => Ok(GeneratedField::UpdatedAtUnixMs),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = MemoryItem;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.MemoryItem")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<MemoryItem, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut slug__ = None;
                let mut name__ = None;
                let mut memory_type__ = None;
                let mut description__ = None;
                let mut body__ = None;
                let mut version__ = None;
                let mut updated_at_unix_ms__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Slug => {
                            if slug__.is_some() {
                                return Err(serde::de::Error::duplicate_field("slug"));
                            }
                            slug__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Name => {
                            if name__.is_some() {
                                return Err(serde::de::Error::duplicate_field("name"));
                            }
                            name__ = Some(map_.next_value()?);
                        }
                        GeneratedField::MemoryType => {
                            if memory_type__.is_some() {
                                return Err(serde::de::Error::duplicate_field("memoryType"));
                            }
                            memory_type__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Description => {
                            if description__.is_some() {
                                return Err(serde::de::Error::duplicate_field("description"));
                            }
                            description__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Body => {
                            if body__.is_some() {
                                return Err(serde::de::Error::duplicate_field("body"));
                            }
                            body__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Version => {
                            if version__.is_some() {
                                return Err(serde::de::Error::duplicate_field("version"));
                            }
                            version__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::UpdatedAtUnixMs => {
                            if updated_at_unix_ms__.is_some() {
                                return Err(serde::de::Error::duplicate_field("updatedAtUnixMs"));
                            }
                            updated_at_unix_ms__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                    }
                }
                Ok(MemoryItem {
                    slug: slug__.unwrap_or_default(),
                    name: name__.unwrap_or_default(),
                    memory_type: memory_type__.unwrap_or_default(),
                    description: description__.unwrap_or_default(),
                    body: body__.unwrap_or_default(),
                    version: version__.unwrap_or_default(),
                    updated_at_unix_ms: updated_at_unix_ms__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.MemoryItem", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for MemoryMutation {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.op != 0 {
            len += 1;
        }
        if self.item.is_some() {
            len += 1;
        }
        if self.expected_version != 0 {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.MemoryMutation", len)?;
        if self.op != 0 {
            let v = MemoryMutationOp::try_from(self.op)
                .map_err(|_| serde::ser::Error::custom(format!("Invalid variant {}", self.op)))?;
            struct_ser.serialize_field("op", &v)?;
        }
        if let Some(v) = self.item.as_ref() {
            struct_ser.serialize_field("item", v)?;
        }
        if self.expected_version != 0 {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("expectedVersion", ToString::to_string(&self.expected_version).as_str())?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for MemoryMutation {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "op",
            "item",
            "expected_version",
            "expectedVersion",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Op,
            Item,
            ExpectedVersion,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "op" => Ok(GeneratedField::Op),
                            "item" => Ok(GeneratedField::Item),
                            "expectedVersion" | "expected_version" => Ok(GeneratedField::ExpectedVersion),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = MemoryMutation;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.MemoryMutation")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<MemoryMutation, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut op__ = None;
                let mut item__ = None;
                let mut expected_version__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Op => {
                            if op__.is_some() {
                                return Err(serde::de::Error::duplicate_field("op"));
                            }
                            op__ = Some(map_.next_value::<MemoryMutationOp>()? as i32);
                        }
                        GeneratedField::Item => {
                            if item__.is_some() {
                                return Err(serde::de::Error::duplicate_field("item"));
                            }
                            item__ = map_.next_value()?;
                        }
                        GeneratedField::ExpectedVersion => {
                            if expected_version__.is_some() {
                                return Err(serde::de::Error::duplicate_field("expectedVersion"));
                            }
                            expected_version__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                    }
                }
                Ok(MemoryMutation {
                    op: op__.unwrap_or_default(),
                    item: item__,
                    expected_version: expected_version__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.MemoryMutation", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for MemoryMutationOp {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let variant = match self {
            Self::Unspecified => "MEMORY_MUTATION_OP_UNSPECIFIED",
            Self::Upsert => "MEMORY_MUTATION_OP_UPSERT",
            Self::Delete => "MEMORY_MUTATION_OP_DELETE",
        };
        serializer.serialize_str(variant)
    }
}
impl<'de> serde::Deserialize<'de> for MemoryMutationOp {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "MEMORY_MUTATION_OP_UNSPECIFIED",
            "MEMORY_MUTATION_OP_UPSERT",
            "MEMORY_MUTATION_OP_DELETE",
        ];

        struct GeneratedVisitor;

        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = MemoryMutationOp;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(formatter, "expected one of: {:?}", &FIELDS)
            }

            fn visit_i64<E>(self, v: i64) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                i32::try_from(v)
                    .ok()
                    .and_then(|x| x.try_into().ok())
                    .ok_or_else(|| {
                        serde::de::Error::invalid_value(serde::de::Unexpected::Signed(v), &self)
                    })
            }

            fn visit_u64<E>(self, v: u64) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                i32::try_from(v)
                    .ok()
                    .and_then(|x| x.try_into().ok())
                    .ok_or_else(|| {
                        serde::de::Error::invalid_value(serde::de::Unexpected::Unsigned(v), &self)
                    })
            }

            fn visit_str<E>(self, value: &str) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                match value {
                    "MEMORY_MUTATION_OP_UNSPECIFIED" => Ok(MemoryMutationOp::Unspecified),
                    "MEMORY_MUTATION_OP_UPSERT" => Ok(MemoryMutationOp::Upsert),
                    "MEMORY_MUTATION_OP_DELETE" => Ok(MemoryMutationOp::Delete),
                    _ => Err(serde::de::Error::unknown_variant(value, FIELDS)),
                }
            }
        }
        deserializer.deserialize_any(GeneratedVisitor)
    }
}
impl serde::Serialize for ModelEndpoint {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.profile_id.is_empty() {
            len += 1;
        }
        if !self.name.is_empty() {
            len += 1;
        }
        if self.kind != 0 {
            len += 1;
        }
        if !self.base_url.is_empty() {
            len += 1;
        }
        if !self.api_key.is_empty() {
            len += 1;
        }
        if !self.model.is_empty() {
            len += 1;
        }
        if self.max_tokens != 0 {
            len += 1;
        }
        if self.temperature.is_some() {
            len += 1;
        }
        if self.stream {
            len += 1;
        }
        if self.use_max_completion_tokens {
            len += 1;
        }
        if !self.extra_headers.is_empty() {
            len += 1;
        }
        if self.reasoning_effort != 0 {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.ModelEndpoint", len)?;
        if !self.profile_id.is_empty() {
            struct_ser.serialize_field("profileId", &self.profile_id)?;
        }
        if !self.name.is_empty() {
            struct_ser.serialize_field("name", &self.name)?;
        }
        if self.kind != 0 {
            let v = ProviderKind::try_from(self.kind)
                .map_err(|_| serde::ser::Error::custom(format!("Invalid variant {}", self.kind)))?;
            struct_ser.serialize_field("kind", &v)?;
        }
        if !self.base_url.is_empty() {
            struct_ser.serialize_field("baseUrl", &self.base_url)?;
        }
        if !self.api_key.is_empty() {
            struct_ser.serialize_field("apiKey", &self.api_key)?;
        }
        if !self.model.is_empty() {
            struct_ser.serialize_field("model", &self.model)?;
        }
        if self.max_tokens != 0 {
            struct_ser.serialize_field("maxTokens", &self.max_tokens)?;
        }
        if let Some(v) = self.temperature.as_ref() {
            struct_ser.serialize_field("temperature", v)?;
        }
        if self.stream {
            struct_ser.serialize_field("stream", &self.stream)?;
        }
        if self.use_max_completion_tokens {
            struct_ser.serialize_field("useMaxCompletionTokens", &self.use_max_completion_tokens)?;
        }
        if !self.extra_headers.is_empty() {
            struct_ser.serialize_field("extraHeaders", &self.extra_headers)?;
        }
        if self.reasoning_effort != 0 {
            let v = ReasoningEffort::try_from(self.reasoning_effort)
                .map_err(|_| serde::ser::Error::custom(format!("Invalid variant {}", self.reasoning_effort)))?;
            struct_ser.serialize_field("reasoningEffort", &v)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ModelEndpoint {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "profile_id",
            "profileId",
            "name",
            "kind",
            "base_url",
            "baseUrl",
            "api_key",
            "apiKey",
            "model",
            "max_tokens",
            "maxTokens",
            "temperature",
            "stream",
            "use_max_completion_tokens",
            "useMaxCompletionTokens",
            "extra_headers",
            "extraHeaders",
            "reasoning_effort",
            "reasoningEffort",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            ProfileId,
            Name,
            Kind,
            BaseUrl,
            ApiKey,
            Model,
            MaxTokens,
            Temperature,
            Stream,
            UseMaxCompletionTokens,
            ExtraHeaders,
            ReasoningEffort,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "profileId" | "profile_id" => Ok(GeneratedField::ProfileId),
                            "name" => Ok(GeneratedField::Name),
                            "kind" => Ok(GeneratedField::Kind),
                            "baseUrl" | "base_url" => Ok(GeneratedField::BaseUrl),
                            "apiKey" | "api_key" => Ok(GeneratedField::ApiKey),
                            "model" => Ok(GeneratedField::Model),
                            "maxTokens" | "max_tokens" => Ok(GeneratedField::MaxTokens),
                            "temperature" => Ok(GeneratedField::Temperature),
                            "stream" => Ok(GeneratedField::Stream),
                            "useMaxCompletionTokens" | "use_max_completion_tokens" => Ok(GeneratedField::UseMaxCompletionTokens),
                            "extraHeaders" | "extra_headers" => Ok(GeneratedField::ExtraHeaders),
                            "reasoningEffort" | "reasoning_effort" => Ok(GeneratedField::ReasoningEffort),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ModelEndpoint;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ModelEndpoint")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ModelEndpoint, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut profile_id__ = None;
                let mut name__ = None;
                let mut kind__ = None;
                let mut base_url__ = None;
                let mut api_key__ = None;
                let mut model__ = None;
                let mut max_tokens__ = None;
                let mut temperature__ = None;
                let mut stream__ = None;
                let mut use_max_completion_tokens__ = None;
                let mut extra_headers__ = None;
                let mut reasoning_effort__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::ProfileId => {
                            if profile_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("profileId"));
                            }
                            profile_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Name => {
                            if name__.is_some() {
                                return Err(serde::de::Error::duplicate_field("name"));
                            }
                            name__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Kind => {
                            if kind__.is_some() {
                                return Err(serde::de::Error::duplicate_field("kind"));
                            }
                            kind__ = Some(map_.next_value::<ProviderKind>()? as i32);
                        }
                        GeneratedField::BaseUrl => {
                            if base_url__.is_some() {
                                return Err(serde::de::Error::duplicate_field("baseUrl"));
                            }
                            base_url__ = Some(map_.next_value()?);
                        }
                        GeneratedField::ApiKey => {
                            if api_key__.is_some() {
                                return Err(serde::de::Error::duplicate_field("apiKey"));
                            }
                            api_key__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Model => {
                            if model__.is_some() {
                                return Err(serde::de::Error::duplicate_field("model"));
                            }
                            model__ = Some(map_.next_value()?);
                        }
                        GeneratedField::MaxTokens => {
                            if max_tokens__.is_some() {
                                return Err(serde::de::Error::duplicate_field("maxTokens"));
                            }
                            max_tokens__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::Temperature => {
                            if temperature__.is_some() {
                                return Err(serde::de::Error::duplicate_field("temperature"));
                            }
                            temperature__ = 
                                map_.next_value::<::std::option::Option<::pbjson::private::NumberDeserialize<_>>>()?.map(|x| x.0)
                            ;
                        }
                        GeneratedField::Stream => {
                            if stream__.is_some() {
                                return Err(serde::de::Error::duplicate_field("stream"));
                            }
                            stream__ = Some(map_.next_value()?);
                        }
                        GeneratedField::UseMaxCompletionTokens => {
                            if use_max_completion_tokens__.is_some() {
                                return Err(serde::de::Error::duplicate_field("useMaxCompletionTokens"));
                            }
                            use_max_completion_tokens__ = Some(map_.next_value()?);
                        }
                        GeneratedField::ExtraHeaders => {
                            if extra_headers__.is_some() {
                                return Err(serde::de::Error::duplicate_field("extraHeaders"));
                            }
                            extra_headers__ = Some(
                                map_.next_value::<std::collections::HashMap<_, _>>()?
                            );
                        }
                        GeneratedField::ReasoningEffort => {
                            if reasoning_effort__.is_some() {
                                return Err(serde::de::Error::duplicate_field("reasoningEffort"));
                            }
                            reasoning_effort__ = Some(map_.next_value::<ReasoningEffort>()? as i32);
                        }
                    }
                }
                Ok(ModelEndpoint {
                    profile_id: profile_id__.unwrap_or_default(),
                    name: name__.unwrap_or_default(),
                    kind: kind__.unwrap_or_default(),
                    base_url: base_url__.unwrap_or_default(),
                    api_key: api_key__.unwrap_or_default(),
                    model: model__.unwrap_or_default(),
                    max_tokens: max_tokens__.unwrap_or_default(),
                    temperature: temperature__,
                    stream: stream__.unwrap_or_default(),
                    use_max_completion_tokens: use_max_completion_tokens__.unwrap_or_default(),
                    extra_headers: extra_headers__.unwrap_or_default(),
                    reasoning_effort: reasoning_effort__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ModelEndpoint", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ModelProfile {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.id.is_empty() {
            len += 1;
        }
        if !self.name.is_empty() {
            len += 1;
        }
        if self.kind != 0 {
            len += 1;
        }
        if !self.base_url.is_empty() {
            len += 1;
        }
        if !self.model.is_empty() {
            len += 1;
        }
        if self.has_api_key {
            len += 1;
        }
        if !self.masked_api_key.is_empty() {
            len += 1;
        }
        if self.max_tokens != 0 {
            len += 1;
        }
        if self.temperature.is_some() {
            len += 1;
        }
        if self.stream {
            len += 1;
        }
        if self.use_max_completion_tokens {
            len += 1;
        }
        if !self.extra_headers.is_empty() {
            len += 1;
        }
        if self.reasoning_effort != 0 {
            len += 1;
        }
        if self.is_default {
            len += 1;
        }
        if self.oauth_connected {
            len += 1;
        }
        if !self.oauth_email.is_empty() {
            len += 1;
        }
        if self.oauth_plan_usage_enabled {
            len += 1;
        }
        if self.oauth_expires_at_unix_ms != 0 {
            len += 1;
        }
        if self.oauth_reauth_required {
            len += 1;
        }
        if !self.compaction_model.is_empty() {
            len += 1;
        }
        if self.compaction_reasoning_effort.is_some() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.ModelProfile", len)?;
        if !self.id.is_empty() {
            struct_ser.serialize_field("id", &self.id)?;
        }
        if !self.name.is_empty() {
            struct_ser.serialize_field("name", &self.name)?;
        }
        if self.kind != 0 {
            let v = ProviderKind::try_from(self.kind)
                .map_err(|_| serde::ser::Error::custom(format!("Invalid variant {}", self.kind)))?;
            struct_ser.serialize_field("kind", &v)?;
        }
        if !self.base_url.is_empty() {
            struct_ser.serialize_field("baseUrl", &self.base_url)?;
        }
        if !self.model.is_empty() {
            struct_ser.serialize_field("model", &self.model)?;
        }
        if self.has_api_key {
            struct_ser.serialize_field("hasApiKey", &self.has_api_key)?;
        }
        if !self.masked_api_key.is_empty() {
            struct_ser.serialize_field("maskedApiKey", &self.masked_api_key)?;
        }
        if self.max_tokens != 0 {
            struct_ser.serialize_field("maxTokens", &self.max_tokens)?;
        }
        if let Some(v) = self.temperature.as_ref() {
            struct_ser.serialize_field("temperature", v)?;
        }
        if self.stream {
            struct_ser.serialize_field("stream", &self.stream)?;
        }
        if self.use_max_completion_tokens {
            struct_ser.serialize_field("useMaxCompletionTokens", &self.use_max_completion_tokens)?;
        }
        if !self.extra_headers.is_empty() {
            struct_ser.serialize_field("extraHeaders", &self.extra_headers)?;
        }
        if self.reasoning_effort != 0 {
            let v = ReasoningEffort::try_from(self.reasoning_effort)
                .map_err(|_| serde::ser::Error::custom(format!("Invalid variant {}", self.reasoning_effort)))?;
            struct_ser.serialize_field("reasoningEffort", &v)?;
        }
        if self.is_default {
            struct_ser.serialize_field("isDefault", &self.is_default)?;
        }
        if self.oauth_connected {
            struct_ser.serialize_field("oauthConnected", &self.oauth_connected)?;
        }
        if !self.oauth_email.is_empty() {
            struct_ser.serialize_field("oauthEmail", &self.oauth_email)?;
        }
        if self.oauth_plan_usage_enabled {
            struct_ser.serialize_field("oauthPlanUsageEnabled", &self.oauth_plan_usage_enabled)?;
        }
        if self.oauth_expires_at_unix_ms != 0 {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("oauthExpiresAtUnixMs", ToString::to_string(&self.oauth_expires_at_unix_ms).as_str())?;
        }
        if self.oauth_reauth_required {
            struct_ser.serialize_field("oauthReauthRequired", &self.oauth_reauth_required)?;
        }
        if !self.compaction_model.is_empty() {
            struct_ser.serialize_field("compactionModel", &self.compaction_model)?;
        }
        if let Some(v) = self.compaction_reasoning_effort.as_ref() {
            let v = ReasoningEffort::try_from(*v)
                .map_err(|_| serde::ser::Error::custom(format!("Invalid variant {}", *v)))?;
            struct_ser.serialize_field("compactionReasoningEffort", &v)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ModelProfile {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "id",
            "name",
            "kind",
            "base_url",
            "baseUrl",
            "model",
            "has_api_key",
            "hasApiKey",
            "masked_api_key",
            "maskedApiKey",
            "max_tokens",
            "maxTokens",
            "temperature",
            "stream",
            "use_max_completion_tokens",
            "useMaxCompletionTokens",
            "extra_headers",
            "extraHeaders",
            "reasoning_effort",
            "reasoningEffort",
            "is_default",
            "isDefault",
            "oauth_connected",
            "oauthConnected",
            "oauth_email",
            "oauthEmail",
            "oauth_plan_usage_enabled",
            "oauthPlanUsageEnabled",
            "oauth_expires_at_unix_ms",
            "oauthExpiresAtUnixMs",
            "oauth_reauth_required",
            "oauthReauthRequired",
            "compaction_model",
            "compactionModel",
            "compaction_reasoning_effort",
            "compactionReasoningEffort",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Id,
            Name,
            Kind,
            BaseUrl,
            Model,
            HasApiKey,
            MaskedApiKey,
            MaxTokens,
            Temperature,
            Stream,
            UseMaxCompletionTokens,
            ExtraHeaders,
            ReasoningEffort,
            IsDefault,
            OauthConnected,
            OauthEmail,
            OauthPlanUsageEnabled,
            OauthExpiresAtUnixMs,
            OauthReauthRequired,
            CompactionModel,
            CompactionReasoningEffort,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "id" => Ok(GeneratedField::Id),
                            "name" => Ok(GeneratedField::Name),
                            "kind" => Ok(GeneratedField::Kind),
                            "baseUrl" | "base_url" => Ok(GeneratedField::BaseUrl),
                            "model" => Ok(GeneratedField::Model),
                            "hasApiKey" | "has_api_key" => Ok(GeneratedField::HasApiKey),
                            "maskedApiKey" | "masked_api_key" => Ok(GeneratedField::MaskedApiKey),
                            "maxTokens" | "max_tokens" => Ok(GeneratedField::MaxTokens),
                            "temperature" => Ok(GeneratedField::Temperature),
                            "stream" => Ok(GeneratedField::Stream),
                            "useMaxCompletionTokens" | "use_max_completion_tokens" => Ok(GeneratedField::UseMaxCompletionTokens),
                            "extraHeaders" | "extra_headers" => Ok(GeneratedField::ExtraHeaders),
                            "reasoningEffort" | "reasoning_effort" => Ok(GeneratedField::ReasoningEffort),
                            "isDefault" | "is_default" => Ok(GeneratedField::IsDefault),
                            "oauthConnected" | "oauth_connected" => Ok(GeneratedField::OauthConnected),
                            "oauthEmail" | "oauth_email" => Ok(GeneratedField::OauthEmail),
                            "oauthPlanUsageEnabled" | "oauth_plan_usage_enabled" => Ok(GeneratedField::OauthPlanUsageEnabled),
                            "oauthExpiresAtUnixMs" | "oauth_expires_at_unix_ms" => Ok(GeneratedField::OauthExpiresAtUnixMs),
                            "oauthReauthRequired" | "oauth_reauth_required" => Ok(GeneratedField::OauthReauthRequired),
                            "compactionModel" | "compaction_model" => Ok(GeneratedField::CompactionModel),
                            "compactionReasoningEffort" | "compaction_reasoning_effort" => Ok(GeneratedField::CompactionReasoningEffort),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ModelProfile;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ModelProfile")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ModelProfile, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut id__ = None;
                let mut name__ = None;
                let mut kind__ = None;
                let mut base_url__ = None;
                let mut model__ = None;
                let mut has_api_key__ = None;
                let mut masked_api_key__ = None;
                let mut max_tokens__ = None;
                let mut temperature__ = None;
                let mut stream__ = None;
                let mut use_max_completion_tokens__ = None;
                let mut extra_headers__ = None;
                let mut reasoning_effort__ = None;
                let mut is_default__ = None;
                let mut oauth_connected__ = None;
                let mut oauth_email__ = None;
                let mut oauth_plan_usage_enabled__ = None;
                let mut oauth_expires_at_unix_ms__ = None;
                let mut oauth_reauth_required__ = None;
                let mut compaction_model__ = None;
                let mut compaction_reasoning_effort__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Id => {
                            if id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("id"));
                            }
                            id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Name => {
                            if name__.is_some() {
                                return Err(serde::de::Error::duplicate_field("name"));
                            }
                            name__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Kind => {
                            if kind__.is_some() {
                                return Err(serde::de::Error::duplicate_field("kind"));
                            }
                            kind__ = Some(map_.next_value::<ProviderKind>()? as i32);
                        }
                        GeneratedField::BaseUrl => {
                            if base_url__.is_some() {
                                return Err(serde::de::Error::duplicate_field("baseUrl"));
                            }
                            base_url__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Model => {
                            if model__.is_some() {
                                return Err(serde::de::Error::duplicate_field("model"));
                            }
                            model__ = Some(map_.next_value()?);
                        }
                        GeneratedField::HasApiKey => {
                            if has_api_key__.is_some() {
                                return Err(serde::de::Error::duplicate_field("hasApiKey"));
                            }
                            has_api_key__ = Some(map_.next_value()?);
                        }
                        GeneratedField::MaskedApiKey => {
                            if masked_api_key__.is_some() {
                                return Err(serde::de::Error::duplicate_field("maskedApiKey"));
                            }
                            masked_api_key__ = Some(map_.next_value()?);
                        }
                        GeneratedField::MaxTokens => {
                            if max_tokens__.is_some() {
                                return Err(serde::de::Error::duplicate_field("maxTokens"));
                            }
                            max_tokens__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::Temperature => {
                            if temperature__.is_some() {
                                return Err(serde::de::Error::duplicate_field("temperature"));
                            }
                            temperature__ = 
                                map_.next_value::<::std::option::Option<::pbjson::private::NumberDeserialize<_>>>()?.map(|x| x.0)
                            ;
                        }
                        GeneratedField::Stream => {
                            if stream__.is_some() {
                                return Err(serde::de::Error::duplicate_field("stream"));
                            }
                            stream__ = Some(map_.next_value()?);
                        }
                        GeneratedField::UseMaxCompletionTokens => {
                            if use_max_completion_tokens__.is_some() {
                                return Err(serde::de::Error::duplicate_field("useMaxCompletionTokens"));
                            }
                            use_max_completion_tokens__ = Some(map_.next_value()?);
                        }
                        GeneratedField::ExtraHeaders => {
                            if extra_headers__.is_some() {
                                return Err(serde::de::Error::duplicate_field("extraHeaders"));
                            }
                            extra_headers__ = Some(
                                map_.next_value::<std::collections::HashMap<_, _>>()?
                            );
                        }
                        GeneratedField::ReasoningEffort => {
                            if reasoning_effort__.is_some() {
                                return Err(serde::de::Error::duplicate_field("reasoningEffort"));
                            }
                            reasoning_effort__ = Some(map_.next_value::<ReasoningEffort>()? as i32);
                        }
                        GeneratedField::IsDefault => {
                            if is_default__.is_some() {
                                return Err(serde::de::Error::duplicate_field("isDefault"));
                            }
                            is_default__ = Some(map_.next_value()?);
                        }
                        GeneratedField::OauthConnected => {
                            if oauth_connected__.is_some() {
                                return Err(serde::de::Error::duplicate_field("oauthConnected"));
                            }
                            oauth_connected__ = Some(map_.next_value()?);
                        }
                        GeneratedField::OauthEmail => {
                            if oauth_email__.is_some() {
                                return Err(serde::de::Error::duplicate_field("oauthEmail"));
                            }
                            oauth_email__ = Some(map_.next_value()?);
                        }
                        GeneratedField::OauthPlanUsageEnabled => {
                            if oauth_plan_usage_enabled__.is_some() {
                                return Err(serde::de::Error::duplicate_field("oauthPlanUsageEnabled"));
                            }
                            oauth_plan_usage_enabled__ = Some(map_.next_value()?);
                        }
                        GeneratedField::OauthExpiresAtUnixMs => {
                            if oauth_expires_at_unix_ms__.is_some() {
                                return Err(serde::de::Error::duplicate_field("oauthExpiresAtUnixMs"));
                            }
                            oauth_expires_at_unix_ms__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::OauthReauthRequired => {
                            if oauth_reauth_required__.is_some() {
                                return Err(serde::de::Error::duplicate_field("oauthReauthRequired"));
                            }
                            oauth_reauth_required__ = Some(map_.next_value()?);
                        }
                        GeneratedField::CompactionModel => {
                            if compaction_model__.is_some() {
                                return Err(serde::de::Error::duplicate_field("compactionModel"));
                            }
                            compaction_model__ = Some(map_.next_value()?);
                        }
                        GeneratedField::CompactionReasoningEffort => {
                            if compaction_reasoning_effort__.is_some() {
                                return Err(serde::de::Error::duplicate_field("compactionReasoningEffort"));
                            }
                            compaction_reasoning_effort__ = map_.next_value::<::std::option::Option<ReasoningEffort>>()?.map(|x| x as i32);
                        }
                    }
                }
                Ok(ModelProfile {
                    id: id__.unwrap_or_default(),
                    name: name__.unwrap_or_default(),
                    kind: kind__.unwrap_or_default(),
                    base_url: base_url__.unwrap_or_default(),
                    model: model__.unwrap_or_default(),
                    has_api_key: has_api_key__.unwrap_or_default(),
                    masked_api_key: masked_api_key__.unwrap_or_default(),
                    max_tokens: max_tokens__.unwrap_or_default(),
                    temperature: temperature__,
                    stream: stream__.unwrap_or_default(),
                    use_max_completion_tokens: use_max_completion_tokens__.unwrap_or_default(),
                    extra_headers: extra_headers__.unwrap_or_default(),
                    reasoning_effort: reasoning_effort__.unwrap_or_default(),
                    is_default: is_default__.unwrap_or_default(),
                    oauth_connected: oauth_connected__.unwrap_or_default(),
                    oauth_email: oauth_email__.unwrap_or_default(),
                    oauth_plan_usage_enabled: oauth_plan_usage_enabled__.unwrap_or_default(),
                    oauth_expires_at_unix_ms: oauth_expires_at_unix_ms__.unwrap_or_default(),
                    oauth_reauth_required: oauth_reauth_required__.unwrap_or_default(),
                    compaction_model: compaction_model__.unwrap_or_default(),
                    compaction_reasoning_effort: compaction_reasoning_effort__,
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ModelProfile", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ModelRouting {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.main.is_some() {
            len += 1;
        }
        if self.evaluator.is_some() {
            len += 1;
        }
        if self.lightweight.is_some() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.ModelRouting", len)?;
        if let Some(v) = self.main.as_ref() {
            struct_ser.serialize_field("main", v)?;
        }
        if let Some(v) = self.evaluator.as_ref() {
            struct_ser.serialize_field("evaluator", v)?;
        }
        if let Some(v) = self.lightweight.as_ref() {
            struct_ser.serialize_field("lightweight", v)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ModelRouting {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "main",
            "evaluator",
            "lightweight",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Main,
            Evaluator,
            Lightweight,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "main" => Ok(GeneratedField::Main),
                            "evaluator" => Ok(GeneratedField::Evaluator),
                            "lightweight" => Ok(GeneratedField::Lightweight),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ModelRouting;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ModelRouting")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ModelRouting, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut main__ = None;
                let mut evaluator__ = None;
                let mut lightweight__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Main => {
                            if main__.is_some() {
                                return Err(serde::de::Error::duplicate_field("main"));
                            }
                            main__ = map_.next_value()?;
                        }
                        GeneratedField::Evaluator => {
                            if evaluator__.is_some() {
                                return Err(serde::de::Error::duplicate_field("evaluator"));
                            }
                            evaluator__ = map_.next_value()?;
                        }
                        GeneratedField::Lightweight => {
                            if lightweight__.is_some() {
                                return Err(serde::de::Error::duplicate_field("lightweight"));
                            }
                            lightweight__ = map_.next_value()?;
                        }
                    }
                }
                Ok(ModelRouting {
                    main: main__,
                    evaluator: evaluator__,
                    lightweight: lightweight__,
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ModelRouting", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for PauseReason {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let variant = match self {
            Self::Unspecified => "PAUSE_REASON_UNSPECIFIED",
            Self::TurnLimit => "PAUSE_REASON_TURN_LIMIT",
            Self::LoopGuard => "PAUSE_REASON_LOOP_GUARD",
            Self::MaxTokens => "PAUSE_REASON_MAX_TOKENS",
            Self::MalformedToolCall => "PAUSE_REASON_MALFORMED_TOOL_CALL",
            Self::UserStopped => "PAUSE_REASON_USER_STOPPED",
        };
        serializer.serialize_str(variant)
    }
}
impl<'de> serde::Deserialize<'de> for PauseReason {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "PAUSE_REASON_UNSPECIFIED",
            "PAUSE_REASON_TURN_LIMIT",
            "PAUSE_REASON_LOOP_GUARD",
            "PAUSE_REASON_MAX_TOKENS",
            "PAUSE_REASON_MALFORMED_TOOL_CALL",
            "PAUSE_REASON_USER_STOPPED",
        ];

        struct GeneratedVisitor;

        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = PauseReason;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(formatter, "expected one of: {:?}", &FIELDS)
            }

            fn visit_i64<E>(self, v: i64) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                i32::try_from(v)
                    .ok()
                    .and_then(|x| x.try_into().ok())
                    .ok_or_else(|| {
                        serde::de::Error::invalid_value(serde::de::Unexpected::Signed(v), &self)
                    })
            }

            fn visit_u64<E>(self, v: u64) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                i32::try_from(v)
                    .ok()
                    .and_then(|x| x.try_into().ok())
                    .ok_or_else(|| {
                        serde::de::Error::invalid_value(serde::de::Unexpected::Unsigned(v), &self)
                    })
            }

            fn visit_str<E>(self, value: &str) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                match value {
                    "PAUSE_REASON_UNSPECIFIED" => Ok(PauseReason::Unspecified),
                    "PAUSE_REASON_TURN_LIMIT" => Ok(PauseReason::TurnLimit),
                    "PAUSE_REASON_LOOP_GUARD" => Ok(PauseReason::LoopGuard),
                    "PAUSE_REASON_MAX_TOKENS" => Ok(PauseReason::MaxTokens),
                    "PAUSE_REASON_MALFORMED_TOOL_CALL" => Ok(PauseReason::MalformedToolCall),
                    "PAUSE_REASON_USER_STOPPED" => Ok(PauseReason::UserStopped),
                    _ => Err(serde::de::Error::unknown_variant(value, FIELDS)),
                }
            }
        }
        deserializer.deserialize_any(GeneratedVisitor)
    }
}
impl serde::Serialize for PermissionMode {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let variant = match self {
            Self::Unspecified => "PERMISSION_MODE_UNSPECIFIED",
            Self::Ask => "PERMISSION_MODE_ASK",
            Self::AutoApprove => "PERMISSION_MODE_AUTO_APPROVE",
            Self::ReadOnly => "PERMISSION_MODE_READ_ONLY",
        };
        serializer.serialize_str(variant)
    }
}
impl<'de> serde::Deserialize<'de> for PermissionMode {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "PERMISSION_MODE_UNSPECIFIED",
            "PERMISSION_MODE_ASK",
            "PERMISSION_MODE_AUTO_APPROVE",
            "PERMISSION_MODE_READ_ONLY",
        ];

        struct GeneratedVisitor;

        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = PermissionMode;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(formatter, "expected one of: {:?}", &FIELDS)
            }

            fn visit_i64<E>(self, v: i64) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                i32::try_from(v)
                    .ok()
                    .and_then(|x| x.try_into().ok())
                    .ok_or_else(|| {
                        serde::de::Error::invalid_value(serde::de::Unexpected::Signed(v), &self)
                    })
            }

            fn visit_u64<E>(self, v: u64) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                i32::try_from(v)
                    .ok()
                    .and_then(|x| x.try_into().ok())
                    .ok_or_else(|| {
                        serde::de::Error::invalid_value(serde::de::Unexpected::Unsigned(v), &self)
                    })
            }

            fn visit_str<E>(self, value: &str) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                match value {
                    "PERMISSION_MODE_UNSPECIFIED" => Ok(PermissionMode::Unspecified),
                    "PERMISSION_MODE_ASK" => Ok(PermissionMode::Ask),
                    "PERMISSION_MODE_AUTO_APPROVE" => Ok(PermissionMode::AutoApprove),
                    "PERMISSION_MODE_READ_ONLY" => Ok(PermissionMode::ReadOnly),
                    _ => Err(serde::de::Error::unknown_variant(value, FIELDS)),
                }
            }
        }
        deserializer.deserialize_any(GeneratedVisitor)
    }
}
impl serde::Serialize for Project {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.id.is_empty() {
            len += 1;
        }
        if !self.tenant_id.is_empty() {
            len += 1;
        }
        if !self.name.is_empty() {
            len += 1;
        }
        if !self.default_repo_url.is_empty() {
            len += 1;
        }
        if !self.default_branch.is_empty() {
            len += 1;
        }
        if !self.git_username.is_empty() {
            len += 1;
        }
        if self.has_git_secret {
            len += 1;
        }
        if !self.default_skill_ids.is_empty() {
            len += 1;
        }
        if !self.default_mcp_ids.is_empty() {
            len += 1;
        }
        if !self.default_model_profile_id.is_empty() {
            len += 1;
        }
        if self.default_policy.is_some() {
            len += 1;
        }
        if self.created_at_unix_ms != 0 {
            len += 1;
        }
        if self.updated_at_unix_ms != 0 {
            len += 1;
        }
        if self.use_default_mcp_ids {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.Project", len)?;
        if !self.id.is_empty() {
            struct_ser.serialize_field("id", &self.id)?;
        }
        if !self.tenant_id.is_empty() {
            struct_ser.serialize_field("tenantId", &self.tenant_id)?;
        }
        if !self.name.is_empty() {
            struct_ser.serialize_field("name", &self.name)?;
        }
        if !self.default_repo_url.is_empty() {
            struct_ser.serialize_field("defaultRepoUrl", &self.default_repo_url)?;
        }
        if !self.default_branch.is_empty() {
            struct_ser.serialize_field("defaultBranch", &self.default_branch)?;
        }
        if !self.git_username.is_empty() {
            struct_ser.serialize_field("gitUsername", &self.git_username)?;
        }
        if self.has_git_secret {
            struct_ser.serialize_field("hasGitSecret", &self.has_git_secret)?;
        }
        if !self.default_skill_ids.is_empty() {
            struct_ser.serialize_field("defaultSkillIds", &self.default_skill_ids)?;
        }
        if !self.default_mcp_ids.is_empty() {
            struct_ser.serialize_field("defaultMcpIds", &self.default_mcp_ids)?;
        }
        if !self.default_model_profile_id.is_empty() {
            struct_ser.serialize_field("defaultModelProfileId", &self.default_model_profile_id)?;
        }
        if let Some(v) = self.default_policy.as_ref() {
            struct_ser.serialize_field("defaultPolicy", v)?;
        }
        if self.created_at_unix_ms != 0 {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("createdAtUnixMs", ToString::to_string(&self.created_at_unix_ms).as_str())?;
        }
        if self.updated_at_unix_ms != 0 {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("updatedAtUnixMs", ToString::to_string(&self.updated_at_unix_ms).as_str())?;
        }
        if self.use_default_mcp_ids {
            struct_ser.serialize_field("useDefaultMcpIds", &self.use_default_mcp_ids)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for Project {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "id",
            "tenant_id",
            "tenantId",
            "name",
            "default_repo_url",
            "defaultRepoUrl",
            "default_branch",
            "defaultBranch",
            "git_username",
            "gitUsername",
            "has_git_secret",
            "hasGitSecret",
            "default_skill_ids",
            "defaultSkillIds",
            "default_mcp_ids",
            "defaultMcpIds",
            "default_model_profile_id",
            "defaultModelProfileId",
            "default_policy",
            "defaultPolicy",
            "created_at_unix_ms",
            "createdAtUnixMs",
            "updated_at_unix_ms",
            "updatedAtUnixMs",
            "use_default_mcp_ids",
            "useDefaultMcpIds",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Id,
            TenantId,
            Name,
            DefaultRepoUrl,
            DefaultBranch,
            GitUsername,
            HasGitSecret,
            DefaultSkillIds,
            DefaultMcpIds,
            DefaultModelProfileId,
            DefaultPolicy,
            CreatedAtUnixMs,
            UpdatedAtUnixMs,
            UseDefaultMcpIds,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "id" => Ok(GeneratedField::Id),
                            "tenantId" | "tenant_id" => Ok(GeneratedField::TenantId),
                            "name" => Ok(GeneratedField::Name),
                            "defaultRepoUrl" | "default_repo_url" => Ok(GeneratedField::DefaultRepoUrl),
                            "defaultBranch" | "default_branch" => Ok(GeneratedField::DefaultBranch),
                            "gitUsername" | "git_username" => Ok(GeneratedField::GitUsername),
                            "hasGitSecret" | "has_git_secret" => Ok(GeneratedField::HasGitSecret),
                            "defaultSkillIds" | "default_skill_ids" => Ok(GeneratedField::DefaultSkillIds),
                            "defaultMcpIds" | "default_mcp_ids" => Ok(GeneratedField::DefaultMcpIds),
                            "defaultModelProfileId" | "default_model_profile_id" => Ok(GeneratedField::DefaultModelProfileId),
                            "defaultPolicy" | "default_policy" => Ok(GeneratedField::DefaultPolicy),
                            "createdAtUnixMs" | "created_at_unix_ms" => Ok(GeneratedField::CreatedAtUnixMs),
                            "updatedAtUnixMs" | "updated_at_unix_ms" => Ok(GeneratedField::UpdatedAtUnixMs),
                            "useDefaultMcpIds" | "use_default_mcp_ids" => Ok(GeneratedField::UseDefaultMcpIds),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = Project;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.Project")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<Project, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut id__ = None;
                let mut tenant_id__ = None;
                let mut name__ = None;
                let mut default_repo_url__ = None;
                let mut default_branch__ = None;
                let mut git_username__ = None;
                let mut has_git_secret__ = None;
                let mut default_skill_ids__ = None;
                let mut default_mcp_ids__ = None;
                let mut default_model_profile_id__ = None;
                let mut default_policy__ = None;
                let mut created_at_unix_ms__ = None;
                let mut updated_at_unix_ms__ = None;
                let mut use_default_mcp_ids__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Id => {
                            if id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("id"));
                            }
                            id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::TenantId => {
                            if tenant_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("tenantId"));
                            }
                            tenant_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Name => {
                            if name__.is_some() {
                                return Err(serde::de::Error::duplicate_field("name"));
                            }
                            name__ = Some(map_.next_value()?);
                        }
                        GeneratedField::DefaultRepoUrl => {
                            if default_repo_url__.is_some() {
                                return Err(serde::de::Error::duplicate_field("defaultRepoUrl"));
                            }
                            default_repo_url__ = Some(map_.next_value()?);
                        }
                        GeneratedField::DefaultBranch => {
                            if default_branch__.is_some() {
                                return Err(serde::de::Error::duplicate_field("defaultBranch"));
                            }
                            default_branch__ = Some(map_.next_value()?);
                        }
                        GeneratedField::GitUsername => {
                            if git_username__.is_some() {
                                return Err(serde::de::Error::duplicate_field("gitUsername"));
                            }
                            git_username__ = Some(map_.next_value()?);
                        }
                        GeneratedField::HasGitSecret => {
                            if has_git_secret__.is_some() {
                                return Err(serde::de::Error::duplicate_field("hasGitSecret"));
                            }
                            has_git_secret__ = Some(map_.next_value()?);
                        }
                        GeneratedField::DefaultSkillIds => {
                            if default_skill_ids__.is_some() {
                                return Err(serde::de::Error::duplicate_field("defaultSkillIds"));
                            }
                            default_skill_ids__ = Some(map_.next_value()?);
                        }
                        GeneratedField::DefaultMcpIds => {
                            if default_mcp_ids__.is_some() {
                                return Err(serde::de::Error::duplicate_field("defaultMcpIds"));
                            }
                            default_mcp_ids__ = Some(map_.next_value()?);
                        }
                        GeneratedField::DefaultModelProfileId => {
                            if default_model_profile_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("defaultModelProfileId"));
                            }
                            default_model_profile_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::DefaultPolicy => {
                            if default_policy__.is_some() {
                                return Err(serde::de::Error::duplicate_field("defaultPolicy"));
                            }
                            default_policy__ = map_.next_value()?;
                        }
                        GeneratedField::CreatedAtUnixMs => {
                            if created_at_unix_ms__.is_some() {
                                return Err(serde::de::Error::duplicate_field("createdAtUnixMs"));
                            }
                            created_at_unix_ms__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::UpdatedAtUnixMs => {
                            if updated_at_unix_ms__.is_some() {
                                return Err(serde::de::Error::duplicate_field("updatedAtUnixMs"));
                            }
                            updated_at_unix_ms__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::UseDefaultMcpIds => {
                            if use_default_mcp_ids__.is_some() {
                                return Err(serde::de::Error::duplicate_field("useDefaultMcpIds"));
                            }
                            use_default_mcp_ids__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(Project {
                    id: id__.unwrap_or_default(),
                    tenant_id: tenant_id__.unwrap_or_default(),
                    name: name__.unwrap_or_default(),
                    default_repo_url: default_repo_url__.unwrap_or_default(),
                    default_branch: default_branch__.unwrap_or_default(),
                    git_username: git_username__.unwrap_or_default(),
                    has_git_secret: has_git_secret__.unwrap_or_default(),
                    default_skill_ids: default_skill_ids__.unwrap_or_default(),
                    default_mcp_ids: default_mcp_ids__.unwrap_or_default(),
                    default_model_profile_id: default_model_profile_id__.unwrap_or_default(),
                    default_policy: default_policy__,
                    created_at_unix_ms: created_at_unix_ms__.unwrap_or_default(),
                    updated_at_unix_ms: updated_at_unix_ms__.unwrap_or_default(),
                    use_default_mcp_ids: use_default_mcp_ids__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.Project", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ProviderKind {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let variant = match self {
            Self::Unspecified => "PROVIDER_KIND_UNSPECIFIED",
            Self::OpenaiCompatible => "PROVIDER_KIND_OPENAI_COMPATIBLE",
            Self::OpenaiResponses => "PROVIDER_KIND_OPENAI_RESPONSES",
            Self::Anthropic => "PROVIDER_KIND_ANTHROPIC",
            Self::Chatgpt => "PROVIDER_KIND_CHATGPT",
        };
        serializer.serialize_str(variant)
    }
}
impl<'de> serde::Deserialize<'de> for ProviderKind {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "PROVIDER_KIND_UNSPECIFIED",
            "PROVIDER_KIND_OPENAI_COMPATIBLE",
            "PROVIDER_KIND_OPENAI_RESPONSES",
            "PROVIDER_KIND_ANTHROPIC",
            "PROVIDER_KIND_CHATGPT",
        ];

        struct GeneratedVisitor;

        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ProviderKind;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(formatter, "expected one of: {:?}", &FIELDS)
            }

            fn visit_i64<E>(self, v: i64) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                i32::try_from(v)
                    .ok()
                    .and_then(|x| x.try_into().ok())
                    .ok_or_else(|| {
                        serde::de::Error::invalid_value(serde::de::Unexpected::Signed(v), &self)
                    })
            }

            fn visit_u64<E>(self, v: u64) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                i32::try_from(v)
                    .ok()
                    .and_then(|x| x.try_into().ok())
                    .ok_or_else(|| {
                        serde::de::Error::invalid_value(serde::de::Unexpected::Unsigned(v), &self)
                    })
            }

            fn visit_str<E>(self, value: &str) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                match value {
                    "PROVIDER_KIND_UNSPECIFIED" => Ok(ProviderKind::Unspecified),
                    "PROVIDER_KIND_OPENAI_COMPATIBLE" => Ok(ProviderKind::OpenaiCompatible),
                    "PROVIDER_KIND_OPENAI_RESPONSES" => Ok(ProviderKind::OpenaiResponses),
                    "PROVIDER_KIND_ANTHROPIC" => Ok(ProviderKind::Anthropic),
                    "PROVIDER_KIND_CHATGPT" => Ok(ProviderKind::Chatgpt),
                    _ => Err(serde::de::Error::unknown_variant(value, FIELDS)),
                }
            }
        }
        deserializer.deserialize_any(GeneratedVisitor)
    }
}
impl serde::Serialize for ProviderModel {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.id.is_empty() {
            len += 1;
        }
        if !self.display_name.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.ProviderModel", len)?;
        if !self.id.is_empty() {
            struct_ser.serialize_field("id", &self.id)?;
        }
        if !self.display_name.is_empty() {
            struct_ser.serialize_field("displayName", &self.display_name)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ProviderModel {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "id",
            "display_name",
            "displayName",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Id,
            DisplayName,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "id" => Ok(GeneratedField::Id),
                            "displayName" | "display_name" => Ok(GeneratedField::DisplayName),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ProviderModel;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ProviderModel")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ProviderModel, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut id__ = None;
                let mut display_name__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Id => {
                            if id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("id"));
                            }
                            id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::DisplayName => {
                            if display_name__.is_some() {
                                return Err(serde::de::Error::duplicate_field("displayName"));
                            }
                            display_name__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(ProviderModel {
                    id: id__.unwrap_or_default(),
                    display_name: display_name__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ProviderModel", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ProviderPreview {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.kind != 0 {
            len += 1;
        }
        if !self.base_url.is_empty() {
            len += 1;
        }
        if !self.api_key.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.ProviderPreview", len)?;
        if self.kind != 0 {
            let v = ProviderKind::try_from(self.kind)
                .map_err(|_| serde::ser::Error::custom(format!("Invalid variant {}", self.kind)))?;
            struct_ser.serialize_field("kind", &v)?;
        }
        if !self.base_url.is_empty() {
            struct_ser.serialize_field("baseUrl", &self.base_url)?;
        }
        if !self.api_key.is_empty() {
            struct_ser.serialize_field("apiKey", &self.api_key)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ProviderPreview {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "kind",
            "base_url",
            "baseUrl",
            "api_key",
            "apiKey",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Kind,
            BaseUrl,
            ApiKey,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "kind" => Ok(GeneratedField::Kind),
                            "baseUrl" | "base_url" => Ok(GeneratedField::BaseUrl),
                            "apiKey" | "api_key" => Ok(GeneratedField::ApiKey),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ProviderPreview;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ProviderPreview")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ProviderPreview, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut kind__ = None;
                let mut base_url__ = None;
                let mut api_key__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Kind => {
                            if kind__.is_some() {
                                return Err(serde::de::Error::duplicate_field("kind"));
                            }
                            kind__ = Some(map_.next_value::<ProviderKind>()? as i32);
                        }
                        GeneratedField::BaseUrl => {
                            if base_url__.is_some() {
                                return Err(serde::de::Error::duplicate_field("baseUrl"));
                            }
                            base_url__ = Some(map_.next_value()?);
                        }
                        GeneratedField::ApiKey => {
                            if api_key__.is_some() {
                                return Err(serde::de::Error::duplicate_field("apiKey"));
                            }
                            api_key__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(ProviderPreview {
                    kind: kind__.unwrap_or_default(),
                    base_url: base_url__.unwrap_or_default(),
                    api_key: api_key__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ProviderPreview", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ReasoningEffort {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let variant = match self {
            Self::Unspecified => "REASONING_EFFORT_UNSPECIFIED",
            Self::Minimal => "REASONING_EFFORT_MINIMAL",
            Self::Low => "REASONING_EFFORT_LOW",
            Self::Medium => "REASONING_EFFORT_MEDIUM",
            Self::High => "REASONING_EFFORT_HIGH",
        };
        serializer.serialize_str(variant)
    }
}
impl<'de> serde::Deserialize<'de> for ReasoningEffort {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "REASONING_EFFORT_UNSPECIFIED",
            "REASONING_EFFORT_MINIMAL",
            "REASONING_EFFORT_LOW",
            "REASONING_EFFORT_MEDIUM",
            "REASONING_EFFORT_HIGH",
        ];

        struct GeneratedVisitor;

        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ReasoningEffort;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(formatter, "expected one of: {:?}", &FIELDS)
            }

            fn visit_i64<E>(self, v: i64) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                i32::try_from(v)
                    .ok()
                    .and_then(|x| x.try_into().ok())
                    .ok_or_else(|| {
                        serde::de::Error::invalid_value(serde::de::Unexpected::Signed(v), &self)
                    })
            }

            fn visit_u64<E>(self, v: u64) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                i32::try_from(v)
                    .ok()
                    .and_then(|x| x.try_into().ok())
                    .ok_or_else(|| {
                        serde::de::Error::invalid_value(serde::de::Unexpected::Unsigned(v), &self)
                    })
            }

            fn visit_str<E>(self, value: &str) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                match value {
                    "REASONING_EFFORT_UNSPECIFIED" => Ok(ReasoningEffort::Unspecified),
                    "REASONING_EFFORT_MINIMAL" => Ok(ReasoningEffort::Minimal),
                    "REASONING_EFFORT_LOW" => Ok(ReasoningEffort::Low),
                    "REASONING_EFFORT_MEDIUM" => Ok(ReasoningEffort::Medium),
                    "REASONING_EFFORT_HIGH" => Ok(ReasoningEffort::High),
                    _ => Err(serde::de::Error::unknown_variant(value, FIELDS)),
                }
            }
        }
        deserializer.deserialize_any(GeneratedVisitor)
    }
}
impl serde::Serialize for ResolveInterruptRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.resolution.is_some() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.ResolveInterruptRequest", len)?;
        if let Some(v) = self.resolution.as_ref() {
            struct_ser.serialize_field("resolution", v)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ResolveInterruptRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "resolution",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Resolution,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "resolution" => Ok(GeneratedField::Resolution),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ResolveInterruptRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ResolveInterruptRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ResolveInterruptRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut resolution__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Resolution => {
                            if resolution__.is_some() {
                                return Err(serde::de::Error::duplicate_field("resolution"));
                            }
                            resolution__ = map_.next_value()?;
                        }
                    }
                }
                Ok(ResolveInterruptRequest {
                    resolution: resolution__,
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ResolveInterruptRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ResolveInterruptResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.ok {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.ResolveInterruptResponse", len)?;
        if self.ok {
            struct_ser.serialize_field("ok", &self.ok)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ResolveInterruptResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "ok",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Ok,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "ok" => Ok(GeneratedField::Ok),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ResolveInterruptResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ResolveInterruptResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ResolveInterruptResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut ok__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Ok => {
                            if ok__.is_some() {
                                return Err(serde::de::Error::duplicate_field("ok"));
                            }
                            ok__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(ResolveInterruptResponse {
                    ok: ok__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ResolveInterruptResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for RunAck {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.run_id.is_empty() {
            len += 1;
        }
        if self.event_seq != 0 {
            len += 1;
        }
        if self.commit_version != 0 {
            len += 1;
        }
        if self.rejected {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.RunAck", len)?;
        if !self.run_id.is_empty() {
            struct_ser.serialize_field("runId", &self.run_id)?;
        }
        if self.event_seq != 0 {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("eventSeq", ToString::to_string(&self.event_seq).as_str())?;
        }
        if self.commit_version != 0 {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("commitVersion", ToString::to_string(&self.commit_version).as_str())?;
        }
        if self.rejected {
            struct_ser.serialize_field("rejected", &self.rejected)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for RunAck {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "run_id",
            "runId",
            "event_seq",
            "eventSeq",
            "commit_version",
            "commitVersion",
            "rejected",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            RunId,
            EventSeq,
            CommitVersion,
            Rejected,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "runId" | "run_id" => Ok(GeneratedField::RunId),
                            "eventSeq" | "event_seq" => Ok(GeneratedField::EventSeq),
                            "commitVersion" | "commit_version" => Ok(GeneratedField::CommitVersion),
                            "rejected" => Ok(GeneratedField::Rejected),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = RunAck;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.RunAck")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<RunAck, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut run_id__ = None;
                let mut event_seq__ = None;
                let mut commit_version__ = None;
                let mut rejected__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::RunId => {
                            if run_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("runId"));
                            }
                            run_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::EventSeq => {
                            if event_seq__.is_some() {
                                return Err(serde::de::Error::duplicate_field("eventSeq"));
                            }
                            event_seq__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::CommitVersion => {
                            if commit_version__.is_some() {
                                return Err(serde::de::Error::duplicate_field("commitVersion"));
                            }
                            commit_version__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::Rejected => {
                            if rejected__.is_some() {
                                return Err(serde::de::Error::duplicate_field("rejected"));
                            }
                            rejected__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(RunAck {
                    run_id: run_id__.unwrap_or_default(),
                    event_seq: event_seq__.unwrap_or_default(),
                    commit_version: commit_version__.unwrap_or_default(),
                    rejected: rejected__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.RunAck", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for RunCompleted {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.git_outcome.is_some() {
            len += 1;
        }
        if self.total_usage.is_some() {
            len += 1;
        }
        if !self.summary.is_empty() {
            len += 1;
        }
        if !self.goal_unverified_reason.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.RunCompleted", len)?;
        if let Some(v) = self.git_outcome.as_ref() {
            struct_ser.serialize_field("gitOutcome", v)?;
        }
        if let Some(v) = self.total_usage.as_ref() {
            struct_ser.serialize_field("totalUsage", v)?;
        }
        if !self.summary.is_empty() {
            struct_ser.serialize_field("summary", &self.summary)?;
        }
        if !self.goal_unverified_reason.is_empty() {
            struct_ser.serialize_field("goalUnverifiedReason", &self.goal_unverified_reason)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for RunCompleted {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "git_outcome",
            "gitOutcome",
            "total_usage",
            "totalUsage",
            "summary",
            "goal_unverified_reason",
            "goalUnverifiedReason",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            GitOutcome,
            TotalUsage,
            Summary,
            GoalUnverifiedReason,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "gitOutcome" | "git_outcome" => Ok(GeneratedField::GitOutcome),
                            "totalUsage" | "total_usage" => Ok(GeneratedField::TotalUsage),
                            "summary" => Ok(GeneratedField::Summary),
                            "goalUnverifiedReason" | "goal_unverified_reason" => Ok(GeneratedField::GoalUnverifiedReason),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = RunCompleted;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.RunCompleted")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<RunCompleted, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut git_outcome__ = None;
                let mut total_usage__ = None;
                let mut summary__ = None;
                let mut goal_unverified_reason__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::GitOutcome => {
                            if git_outcome__.is_some() {
                                return Err(serde::de::Error::duplicate_field("gitOutcome"));
                            }
                            git_outcome__ = map_.next_value()?;
                        }
                        GeneratedField::TotalUsage => {
                            if total_usage__.is_some() {
                                return Err(serde::de::Error::duplicate_field("totalUsage"));
                            }
                            total_usage__ = map_.next_value()?;
                        }
                        GeneratedField::Summary => {
                            if summary__.is_some() {
                                return Err(serde::de::Error::duplicate_field("summary"));
                            }
                            summary__ = Some(map_.next_value()?);
                        }
                        GeneratedField::GoalUnverifiedReason => {
                            if goal_unverified_reason__.is_some() {
                                return Err(serde::de::Error::duplicate_field("goalUnverifiedReason"));
                            }
                            goal_unverified_reason__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(RunCompleted {
                    git_outcome: git_outcome__,
                    total_usage: total_usage__,
                    summary: summary__.unwrap_or_default(),
                    goal_unverified_reason: goal_unverified_reason__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.RunCompleted", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for RunEvent {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.run_id.is_empty() {
            len += 1;
        }
        if !self.session_id.is_empty() {
            len += 1;
        }
        if self.seq != 0 {
            len += 1;
        }
        if self.timestamp_unix_ms != 0 {
            len += 1;
        }
        if self.payload.is_some() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.RunEvent", len)?;
        if !self.run_id.is_empty() {
            struct_ser.serialize_field("runId", &self.run_id)?;
        }
        if !self.session_id.is_empty() {
            struct_ser.serialize_field("sessionId", &self.session_id)?;
        }
        if self.seq != 0 {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("seq", ToString::to_string(&self.seq).as_str())?;
        }
        if self.timestamp_unix_ms != 0 {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("timestampUnixMs", ToString::to_string(&self.timestamp_unix_ms).as_str())?;
        }
        if let Some(v) = self.payload.as_ref() {
            match v {
                run_event::Payload::StatusChanged(v) => {
                    struct_ser.serialize_field("statusChanged", v)?;
                }
                run_event::Payload::StreamDelta(v) => {
                    struct_ser.serialize_field("streamDelta", v)?;
                }
                run_event::Payload::MessageAppended(v) => {
                    struct_ser.serialize_field("messageAppended", v)?;
                }
                run_event::Payload::TodosUpdated(v) => {
                    struct_ser.serialize_field("todosUpdated", v)?;
                }
                run_event::Payload::InterruptRaised(v) => {
                    struct_ser.serialize_field("interruptRaised", v)?;
                }
                run_event::Payload::InterruptResolved(v) => {
                    struct_ser.serialize_field("interruptResolved", v)?;
                }
                run_event::Payload::FileChanged(v) => {
                    struct_ser.serialize_field("fileChanged", v)?;
                }
                run_event::Payload::ArtifactUploaded(v) => {
                    struct_ser.serialize_field("artifactUploaded", v)?;
                }
                run_event::Payload::UsageRecorded(v) => {
                    struct_ser.serialize_field("usageRecorded", v)?;
                }
                run_event::Payload::ImageBuildLog(v) => {
                    struct_ser.serialize_field("imageBuildLog", v)?;
                }
                run_event::Payload::RunCompleted(v) => {
                    struct_ser.serialize_field("runCompleted", v)?;
                }
                run_event::Payload::RunFailed(v) => {
                    struct_ser.serialize_field("runFailed", v)?;
                }
                run_event::Payload::RunPaused(v) => {
                    struct_ser.serialize_field("runPaused", v)?;
                }
                run_event::Payload::McpDiscovery(v) => {
                    struct_ser.serialize_field("mcpDiscovery", v)?;
                }
            }
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for RunEvent {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "run_id",
            "runId",
            "session_id",
            "sessionId",
            "seq",
            "timestamp_unix_ms",
            "timestampUnixMs",
            "status_changed",
            "statusChanged",
            "stream_delta",
            "streamDelta",
            "message_appended",
            "messageAppended",
            "todos_updated",
            "todosUpdated",
            "interrupt_raised",
            "interruptRaised",
            "interrupt_resolved",
            "interruptResolved",
            "file_changed",
            "fileChanged",
            "artifact_uploaded",
            "artifactUploaded",
            "usage_recorded",
            "usageRecorded",
            "image_build_log",
            "imageBuildLog",
            "run_completed",
            "runCompleted",
            "run_failed",
            "runFailed",
            "run_paused",
            "runPaused",
            "mcp_discovery",
            "mcpDiscovery",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            RunId,
            SessionId,
            Seq,
            TimestampUnixMs,
            StatusChanged,
            StreamDelta,
            MessageAppended,
            TodosUpdated,
            InterruptRaised,
            InterruptResolved,
            FileChanged,
            ArtifactUploaded,
            UsageRecorded,
            ImageBuildLog,
            RunCompleted,
            RunFailed,
            RunPaused,
            McpDiscovery,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "runId" | "run_id" => Ok(GeneratedField::RunId),
                            "sessionId" | "session_id" => Ok(GeneratedField::SessionId),
                            "seq" => Ok(GeneratedField::Seq),
                            "timestampUnixMs" | "timestamp_unix_ms" => Ok(GeneratedField::TimestampUnixMs),
                            "statusChanged" | "status_changed" => Ok(GeneratedField::StatusChanged),
                            "streamDelta" | "stream_delta" => Ok(GeneratedField::StreamDelta),
                            "messageAppended" | "message_appended" => Ok(GeneratedField::MessageAppended),
                            "todosUpdated" | "todos_updated" => Ok(GeneratedField::TodosUpdated),
                            "interruptRaised" | "interrupt_raised" => Ok(GeneratedField::InterruptRaised),
                            "interruptResolved" | "interrupt_resolved" => Ok(GeneratedField::InterruptResolved),
                            "fileChanged" | "file_changed" => Ok(GeneratedField::FileChanged),
                            "artifactUploaded" | "artifact_uploaded" => Ok(GeneratedField::ArtifactUploaded),
                            "usageRecorded" | "usage_recorded" => Ok(GeneratedField::UsageRecorded),
                            "imageBuildLog" | "image_build_log" => Ok(GeneratedField::ImageBuildLog),
                            "runCompleted" | "run_completed" => Ok(GeneratedField::RunCompleted),
                            "runFailed" | "run_failed" => Ok(GeneratedField::RunFailed),
                            "runPaused" | "run_paused" => Ok(GeneratedField::RunPaused),
                            "mcpDiscovery" | "mcp_discovery" => Ok(GeneratedField::McpDiscovery),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = RunEvent;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.RunEvent")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<RunEvent, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut run_id__ = None;
                let mut session_id__ = None;
                let mut seq__ = None;
                let mut timestamp_unix_ms__ = None;
                let mut payload__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::RunId => {
                            if run_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("runId"));
                            }
                            run_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::SessionId => {
                            if session_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("sessionId"));
                            }
                            session_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Seq => {
                            if seq__.is_some() {
                                return Err(serde::de::Error::duplicate_field("seq"));
                            }
                            seq__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::TimestampUnixMs => {
                            if timestamp_unix_ms__.is_some() {
                                return Err(serde::de::Error::duplicate_field("timestampUnixMs"));
                            }
                            timestamp_unix_ms__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::StatusChanged => {
                            if payload__.is_some() {
                                return Err(serde::de::Error::duplicate_field("statusChanged"));
                            }
                            payload__ = map_.next_value::<::std::option::Option<_>>()?.map(run_event::Payload::StatusChanged)
;
                        }
                        GeneratedField::StreamDelta => {
                            if payload__.is_some() {
                                return Err(serde::de::Error::duplicate_field("streamDelta"));
                            }
                            payload__ = map_.next_value::<::std::option::Option<_>>()?.map(run_event::Payload::StreamDelta)
;
                        }
                        GeneratedField::MessageAppended => {
                            if payload__.is_some() {
                                return Err(serde::de::Error::duplicate_field("messageAppended"));
                            }
                            payload__ = map_.next_value::<::std::option::Option<_>>()?.map(run_event::Payload::MessageAppended)
;
                        }
                        GeneratedField::TodosUpdated => {
                            if payload__.is_some() {
                                return Err(serde::de::Error::duplicate_field("todosUpdated"));
                            }
                            payload__ = map_.next_value::<::std::option::Option<_>>()?.map(run_event::Payload::TodosUpdated)
;
                        }
                        GeneratedField::InterruptRaised => {
                            if payload__.is_some() {
                                return Err(serde::de::Error::duplicate_field("interruptRaised"));
                            }
                            payload__ = map_.next_value::<::std::option::Option<_>>()?.map(run_event::Payload::InterruptRaised)
;
                        }
                        GeneratedField::InterruptResolved => {
                            if payload__.is_some() {
                                return Err(serde::de::Error::duplicate_field("interruptResolved"));
                            }
                            payload__ = map_.next_value::<::std::option::Option<_>>()?.map(run_event::Payload::InterruptResolved)
;
                        }
                        GeneratedField::FileChanged => {
                            if payload__.is_some() {
                                return Err(serde::de::Error::duplicate_field("fileChanged"));
                            }
                            payload__ = map_.next_value::<::std::option::Option<_>>()?.map(run_event::Payload::FileChanged)
;
                        }
                        GeneratedField::ArtifactUploaded => {
                            if payload__.is_some() {
                                return Err(serde::de::Error::duplicate_field("artifactUploaded"));
                            }
                            payload__ = map_.next_value::<::std::option::Option<_>>()?.map(run_event::Payload::ArtifactUploaded)
;
                        }
                        GeneratedField::UsageRecorded => {
                            if payload__.is_some() {
                                return Err(serde::de::Error::duplicate_field("usageRecorded"));
                            }
                            payload__ = map_.next_value::<::std::option::Option<_>>()?.map(run_event::Payload::UsageRecorded)
;
                        }
                        GeneratedField::ImageBuildLog => {
                            if payload__.is_some() {
                                return Err(serde::de::Error::duplicate_field("imageBuildLog"));
                            }
                            payload__ = map_.next_value::<::std::option::Option<_>>()?.map(run_event::Payload::ImageBuildLog);
                        }
                        GeneratedField::RunCompleted => {
                            if payload__.is_some() {
                                return Err(serde::de::Error::duplicate_field("runCompleted"));
                            }
                            payload__ = map_.next_value::<::std::option::Option<_>>()?.map(run_event::Payload::RunCompleted)
;
                        }
                        GeneratedField::RunFailed => {
                            if payload__.is_some() {
                                return Err(serde::de::Error::duplicate_field("runFailed"));
                            }
                            payload__ = map_.next_value::<::std::option::Option<_>>()?.map(run_event::Payload::RunFailed)
;
                        }
                        GeneratedField::RunPaused => {
                            if payload__.is_some() {
                                return Err(serde::de::Error::duplicate_field("runPaused"));
                            }
                            payload__ = map_.next_value::<::std::option::Option<_>>()?.map(run_event::Payload::RunPaused)
;
                        }
                        GeneratedField::McpDiscovery => {
                            if payload__.is_some() {
                                return Err(serde::de::Error::duplicate_field("mcpDiscovery"));
                            }
                            payload__ = map_.next_value::<::std::option::Option<_>>()?.map(run_event::Payload::McpDiscovery)
;
                        }
                    }
                }
                Ok(RunEvent {
                    run_id: run_id__.unwrap_or_default(),
                    session_id: session_id__.unwrap_or_default(),
                    seq: seq__.unwrap_or_default(),
                    timestamp_unix_ms: timestamp_unix_ms__.unwrap_or_default(),
                    payload: payload__,
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.RunEvent", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for RunFailed {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.code.is_empty() {
            len += 1;
        }
        if !self.message.is_empty() {
            len += 1;
        }
        if self.retryable {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.RunFailed", len)?;
        if !self.code.is_empty() {
            struct_ser.serialize_field("code", &self.code)?;
        }
        if !self.message.is_empty() {
            struct_ser.serialize_field("message", &self.message)?;
        }
        if self.retryable {
            struct_ser.serialize_field("retryable", &self.retryable)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for RunFailed {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "code",
            "message",
            "retryable",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Code,
            Message,
            Retryable,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "code" => Ok(GeneratedField::Code),
                            "message" => Ok(GeneratedField::Message),
                            "retryable" => Ok(GeneratedField::Retryable),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = RunFailed;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.RunFailed")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<RunFailed, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut code__ = None;
                let mut message__ = None;
                let mut retryable__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Code => {
                            if code__.is_some() {
                                return Err(serde::de::Error::duplicate_field("code"));
                            }
                            code__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Message => {
                            if message__.is_some() {
                                return Err(serde::de::Error::duplicate_field("message"));
                            }
                            message__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Retryable => {
                            if retryable__.is_some() {
                                return Err(serde::de::Error::duplicate_field("retryable"));
                            }
                            retryable__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(RunFailed {
                    code: code__.unwrap_or_default(),
                    message: message__.unwrap_or_default(),
                    retryable: retryable__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.RunFailed", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for RunPaused {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.reason != 0 {
            len += 1;
        }
        if !self.detail.is_empty() {
            len += 1;
        }
        if !self.handoff_summary.is_empty() {
            len += 1;
        }
        if self.git_outcome.is_some() {
            len += 1;
        }
        if self.total_usage.is_some() {
            len += 1;
        }
        if !self.goal_unverified_reason.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.RunPaused", len)?;
        if self.reason != 0 {
            let v = PauseReason::try_from(self.reason)
                .map_err(|_| serde::ser::Error::custom(format!("Invalid variant {}", self.reason)))?;
            struct_ser.serialize_field("reason", &v)?;
        }
        if !self.detail.is_empty() {
            struct_ser.serialize_field("detail", &self.detail)?;
        }
        if !self.handoff_summary.is_empty() {
            struct_ser.serialize_field("handoffSummary", &self.handoff_summary)?;
        }
        if let Some(v) = self.git_outcome.as_ref() {
            struct_ser.serialize_field("gitOutcome", v)?;
        }
        if let Some(v) = self.total_usage.as_ref() {
            struct_ser.serialize_field("totalUsage", v)?;
        }
        if !self.goal_unverified_reason.is_empty() {
            struct_ser.serialize_field("goalUnverifiedReason", &self.goal_unverified_reason)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for RunPaused {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "reason",
            "detail",
            "handoff_summary",
            "handoffSummary",
            "git_outcome",
            "gitOutcome",
            "total_usage",
            "totalUsage",
            "goal_unverified_reason",
            "goalUnverifiedReason",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Reason,
            Detail,
            HandoffSummary,
            GitOutcome,
            TotalUsage,
            GoalUnverifiedReason,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "reason" => Ok(GeneratedField::Reason),
                            "detail" => Ok(GeneratedField::Detail),
                            "handoffSummary" | "handoff_summary" => Ok(GeneratedField::HandoffSummary),
                            "gitOutcome" | "git_outcome" => Ok(GeneratedField::GitOutcome),
                            "totalUsage" | "total_usage" => Ok(GeneratedField::TotalUsage),
                            "goalUnverifiedReason" | "goal_unverified_reason" => Ok(GeneratedField::GoalUnverifiedReason),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = RunPaused;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.RunPaused")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<RunPaused, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut reason__ = None;
                let mut detail__ = None;
                let mut handoff_summary__ = None;
                let mut git_outcome__ = None;
                let mut total_usage__ = None;
                let mut goal_unverified_reason__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Reason => {
                            if reason__.is_some() {
                                return Err(serde::de::Error::duplicate_field("reason"));
                            }
                            reason__ = Some(map_.next_value::<PauseReason>()? as i32);
                        }
                        GeneratedField::Detail => {
                            if detail__.is_some() {
                                return Err(serde::de::Error::duplicate_field("detail"));
                            }
                            detail__ = Some(map_.next_value()?);
                        }
                        GeneratedField::HandoffSummary => {
                            if handoff_summary__.is_some() {
                                return Err(serde::de::Error::duplicate_field("handoffSummary"));
                            }
                            handoff_summary__ = Some(map_.next_value()?);
                        }
                        GeneratedField::GitOutcome => {
                            if git_outcome__.is_some() {
                                return Err(serde::de::Error::duplicate_field("gitOutcome"));
                            }
                            git_outcome__ = map_.next_value()?;
                        }
                        GeneratedField::TotalUsage => {
                            if total_usage__.is_some() {
                                return Err(serde::de::Error::duplicate_field("totalUsage"));
                            }
                            total_usage__ = map_.next_value()?;
                        }
                        GeneratedField::GoalUnverifiedReason => {
                            if goal_unverified_reason__.is_some() {
                                return Err(serde::de::Error::duplicate_field("goalUnverifiedReason"));
                            }
                            goal_unverified_reason__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(RunPaused {
                    reason: reason__.unwrap_or_default(),
                    detail: detail__.unwrap_or_default(),
                    handoff_summary: handoff_summary__.unwrap_or_default(),
                    git_outcome: git_outcome__,
                    total_usage: total_usage__,
                    goal_unverified_reason: goal_unverified_reason__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.RunPaused", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for RunRecord {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.run_id.is_empty() {
            len += 1;
        }
        if !self.session_id.is_empty() {
            len += 1;
        }
        if !self.project_id.is_empty() {
            len += 1;
        }
        if !self.worker_id.is_empty() {
            len += 1;
        }
        if self.status != 0 {
            len += 1;
        }
        if !self.error_message.is_empty() {
            len += 1;
        }
        if self.started_at_unix_ms != 0 {
            len += 1;
        }
        if self.finished_at_unix_ms != 0 {
            len += 1;
        }
        if self.latest_seq != 0 {
            len += 1;
        }
        if self.pause_reason != 0 {
            len += 1;
        }
        if !self.pause_detail.is_empty() {
            len += 1;
        }
        if !self.goal_unverified_reason.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.RunRecord", len)?;
        if !self.run_id.is_empty() {
            struct_ser.serialize_field("runId", &self.run_id)?;
        }
        if !self.session_id.is_empty() {
            struct_ser.serialize_field("sessionId", &self.session_id)?;
        }
        if !self.project_id.is_empty() {
            struct_ser.serialize_field("projectId", &self.project_id)?;
        }
        if !self.worker_id.is_empty() {
            struct_ser.serialize_field("workerId", &self.worker_id)?;
        }
        if self.status != 0 {
            let v = RunStatus::try_from(self.status)
                .map_err(|_| serde::ser::Error::custom(format!("Invalid variant {}", self.status)))?;
            struct_ser.serialize_field("status", &v)?;
        }
        if !self.error_message.is_empty() {
            struct_ser.serialize_field("errorMessage", &self.error_message)?;
        }
        if self.started_at_unix_ms != 0 {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("startedAtUnixMs", ToString::to_string(&self.started_at_unix_ms).as_str())?;
        }
        if self.finished_at_unix_ms != 0 {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("finishedAtUnixMs", ToString::to_string(&self.finished_at_unix_ms).as_str())?;
        }
        if self.latest_seq != 0 {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("latestSeq", ToString::to_string(&self.latest_seq).as_str())?;
        }
        if self.pause_reason != 0 {
            let v = PauseReason::try_from(self.pause_reason)
                .map_err(|_| serde::ser::Error::custom(format!("Invalid variant {}", self.pause_reason)))?;
            struct_ser.serialize_field("pauseReason", &v)?;
        }
        if !self.pause_detail.is_empty() {
            struct_ser.serialize_field("pauseDetail", &self.pause_detail)?;
        }
        if !self.goal_unverified_reason.is_empty() {
            struct_ser.serialize_field("goalUnverifiedReason", &self.goal_unverified_reason)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for RunRecord {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "run_id",
            "runId",
            "session_id",
            "sessionId",
            "project_id",
            "projectId",
            "worker_id",
            "workerId",
            "status",
            "error_message",
            "errorMessage",
            "started_at_unix_ms",
            "startedAtUnixMs",
            "finished_at_unix_ms",
            "finishedAtUnixMs",
            "latest_seq",
            "latestSeq",
            "pause_reason",
            "pauseReason",
            "pause_detail",
            "pauseDetail",
            "goal_unverified_reason",
            "goalUnverifiedReason",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            RunId,
            SessionId,
            ProjectId,
            WorkerId,
            Status,
            ErrorMessage,
            StartedAtUnixMs,
            FinishedAtUnixMs,
            LatestSeq,
            PauseReason,
            PauseDetail,
            GoalUnverifiedReason,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "runId" | "run_id" => Ok(GeneratedField::RunId),
                            "sessionId" | "session_id" => Ok(GeneratedField::SessionId),
                            "projectId" | "project_id" => Ok(GeneratedField::ProjectId),
                            "workerId" | "worker_id" => Ok(GeneratedField::WorkerId),
                            "status" => Ok(GeneratedField::Status),
                            "errorMessage" | "error_message" => Ok(GeneratedField::ErrorMessage),
                            "startedAtUnixMs" | "started_at_unix_ms" => Ok(GeneratedField::StartedAtUnixMs),
                            "finishedAtUnixMs" | "finished_at_unix_ms" => Ok(GeneratedField::FinishedAtUnixMs),
                            "latestSeq" | "latest_seq" => Ok(GeneratedField::LatestSeq),
                            "pauseReason" | "pause_reason" => Ok(GeneratedField::PauseReason),
                            "pauseDetail" | "pause_detail" => Ok(GeneratedField::PauseDetail),
                            "goalUnverifiedReason" | "goal_unverified_reason" => Ok(GeneratedField::GoalUnverifiedReason),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = RunRecord;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.RunRecord")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<RunRecord, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut run_id__ = None;
                let mut session_id__ = None;
                let mut project_id__ = None;
                let mut worker_id__ = None;
                let mut status__ = None;
                let mut error_message__ = None;
                let mut started_at_unix_ms__ = None;
                let mut finished_at_unix_ms__ = None;
                let mut latest_seq__ = None;
                let mut pause_reason__ = None;
                let mut pause_detail__ = None;
                let mut goal_unverified_reason__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::RunId => {
                            if run_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("runId"));
                            }
                            run_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::SessionId => {
                            if session_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("sessionId"));
                            }
                            session_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::ProjectId => {
                            if project_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("projectId"));
                            }
                            project_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::WorkerId => {
                            if worker_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("workerId"));
                            }
                            worker_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Status => {
                            if status__.is_some() {
                                return Err(serde::de::Error::duplicate_field("status"));
                            }
                            status__ = Some(map_.next_value::<RunStatus>()? as i32);
                        }
                        GeneratedField::ErrorMessage => {
                            if error_message__.is_some() {
                                return Err(serde::de::Error::duplicate_field("errorMessage"));
                            }
                            error_message__ = Some(map_.next_value()?);
                        }
                        GeneratedField::StartedAtUnixMs => {
                            if started_at_unix_ms__.is_some() {
                                return Err(serde::de::Error::duplicate_field("startedAtUnixMs"));
                            }
                            started_at_unix_ms__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::FinishedAtUnixMs => {
                            if finished_at_unix_ms__.is_some() {
                                return Err(serde::de::Error::duplicate_field("finishedAtUnixMs"));
                            }
                            finished_at_unix_ms__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::LatestSeq => {
                            if latest_seq__.is_some() {
                                return Err(serde::de::Error::duplicate_field("latestSeq"));
                            }
                            latest_seq__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::PauseReason => {
                            if pause_reason__.is_some() {
                                return Err(serde::de::Error::duplicate_field("pauseReason"));
                            }
                            pause_reason__ = Some(map_.next_value::<PauseReason>()? as i32);
                        }
                        GeneratedField::PauseDetail => {
                            if pause_detail__.is_some() {
                                return Err(serde::de::Error::duplicate_field("pauseDetail"));
                            }
                            pause_detail__ = Some(map_.next_value()?);
                        }
                        GeneratedField::GoalUnverifiedReason => {
                            if goal_unverified_reason__.is_some() {
                                return Err(serde::de::Error::duplicate_field("goalUnverifiedReason"));
                            }
                            goal_unverified_reason__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(RunRecord {
                    run_id: run_id__.unwrap_or_default(),
                    session_id: session_id__.unwrap_or_default(),
                    project_id: project_id__.unwrap_or_default(),
                    worker_id: worker_id__.unwrap_or_default(),
                    status: status__.unwrap_or_default(),
                    error_message: error_message__.unwrap_or_default(),
                    started_at_unix_ms: started_at_unix_ms__.unwrap_or_default(),
                    finished_at_unix_ms: finished_at_unix_ms__.unwrap_or_default(),
                    latest_seq: latest_seq__.unwrap_or_default(),
                    pause_reason: pause_reason__.unwrap_or_default(),
                    pause_detail: pause_detail__.unwrap_or_default(),
                    goal_unverified_reason: goal_unverified_reason__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.RunRecord", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for RunStatus {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let variant = match self {
            Self::Unspecified => "RUN_STATUS_UNSPECIFIED",
            Self::Queued => "RUN_STATUS_QUEUED",
            Self::BuildingImage => "RUN_STATUS_BUILDING_IMAGE",
            Self::StartingPod => "RUN_STATUS_STARTING_POD",
            Self::Materializing => "RUN_STATUS_MATERIALIZING",
            Self::Running => "RUN_STATUS_RUNNING",
            Self::WaitingApproval => "RUN_STATUS_WAITING_APPROVAL",
            Self::Finalizing => "RUN_STATUS_FINALIZING",
            Self::Completed => "RUN_STATUS_COMPLETED",
            Self::Failed => "RUN_STATUS_FAILED",
            Self::Cancelled => "RUN_STATUS_CANCELLED",
            Self::FailedWorkerLost => "RUN_STATUS_FAILED_WORKER_LOST",
            Self::Paused => "RUN_STATUS_PAUSED",
        };
        serializer.serialize_str(variant)
    }
}
impl<'de> serde::Deserialize<'de> for RunStatus {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "RUN_STATUS_UNSPECIFIED",
            "RUN_STATUS_QUEUED",
            "RUN_STATUS_BUILDING_IMAGE",
            "RUN_STATUS_STARTING_POD",
            "RUN_STATUS_MATERIALIZING",
            "RUN_STATUS_RUNNING",
            "RUN_STATUS_WAITING_APPROVAL",
            "RUN_STATUS_FINALIZING",
            "RUN_STATUS_COMPLETED",
            "RUN_STATUS_FAILED",
            "RUN_STATUS_CANCELLED",
            "RUN_STATUS_FAILED_WORKER_LOST",
            "RUN_STATUS_PAUSED",
        ];

        struct GeneratedVisitor;

        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = RunStatus;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(formatter, "expected one of: {:?}", &FIELDS)
            }

            fn visit_i64<E>(self, v: i64) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                i32::try_from(v)
                    .ok()
                    .and_then(|x| x.try_into().ok())
                    .ok_or_else(|| {
                        serde::de::Error::invalid_value(serde::de::Unexpected::Signed(v), &self)
                    })
            }

            fn visit_u64<E>(self, v: u64) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                i32::try_from(v)
                    .ok()
                    .and_then(|x| x.try_into().ok())
                    .ok_or_else(|| {
                        serde::de::Error::invalid_value(serde::de::Unexpected::Unsigned(v), &self)
                    })
            }

            fn visit_str<E>(self, value: &str) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                match value {
                    "RUN_STATUS_UNSPECIFIED" => Ok(RunStatus::Unspecified),
                    "RUN_STATUS_QUEUED" => Ok(RunStatus::Queued),
                    "RUN_STATUS_BUILDING_IMAGE" => Ok(RunStatus::BuildingImage),
                    "RUN_STATUS_STARTING_POD" => Ok(RunStatus::StartingPod),
                    "RUN_STATUS_MATERIALIZING" => Ok(RunStatus::Materializing),
                    "RUN_STATUS_RUNNING" => Ok(RunStatus::Running),
                    "RUN_STATUS_WAITING_APPROVAL" => Ok(RunStatus::WaitingApproval),
                    "RUN_STATUS_FINALIZING" => Ok(RunStatus::Finalizing),
                    "RUN_STATUS_COMPLETED" => Ok(RunStatus::Completed),
                    "RUN_STATUS_FAILED" => Ok(RunStatus::Failed),
                    "RUN_STATUS_CANCELLED" => Ok(RunStatus::Cancelled),
                    "RUN_STATUS_FAILED_WORKER_LOST" => Ok(RunStatus::FailedWorkerLost),
                    "RUN_STATUS_PAUSED" => Ok(RunStatus::Paused),
                    _ => Err(serde::de::Error::unknown_variant(value, FIELDS)),
                }
            }
        }
        deserializer.deserialize_any(GeneratedVisitor)
    }
}
impl serde::Serialize for RunStatusChanged {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.status != 0 {
            len += 1;
        }
        if !self.detail.is_empty() {
            len += 1;
        }
        if !self.worker_id.is_empty() {
            len += 1;
        }
        if self.round != 0 {
            len += 1;
        }
        if self.max_rounds != 0 {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.RunStatusChanged", len)?;
        if self.status != 0 {
            let v = RunStatus::try_from(self.status)
                .map_err(|_| serde::ser::Error::custom(format!("Invalid variant {}", self.status)))?;
            struct_ser.serialize_field("status", &v)?;
        }
        if !self.detail.is_empty() {
            struct_ser.serialize_field("detail", &self.detail)?;
        }
        if !self.worker_id.is_empty() {
            struct_ser.serialize_field("workerId", &self.worker_id)?;
        }
        if self.round != 0 {
            struct_ser.serialize_field("round", &self.round)?;
        }
        if self.max_rounds != 0 {
            struct_ser.serialize_field("maxRounds", &self.max_rounds)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for RunStatusChanged {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "status",
            "detail",
            "worker_id",
            "workerId",
            "round",
            "max_rounds",
            "maxRounds",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Status,
            Detail,
            WorkerId,
            Round,
            MaxRounds,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "status" => Ok(GeneratedField::Status),
                            "detail" => Ok(GeneratedField::Detail),
                            "workerId" | "worker_id" => Ok(GeneratedField::WorkerId),
                            "round" => Ok(GeneratedField::Round),
                            "maxRounds" | "max_rounds" => Ok(GeneratedField::MaxRounds),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = RunStatusChanged;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.RunStatusChanged")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<RunStatusChanged, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut status__ = None;
                let mut detail__ = None;
                let mut worker_id__ = None;
                let mut round__ = None;
                let mut max_rounds__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Status => {
                            if status__.is_some() {
                                return Err(serde::de::Error::duplicate_field("status"));
                            }
                            status__ = Some(map_.next_value::<RunStatus>()? as i32);
                        }
                        GeneratedField::Detail => {
                            if detail__.is_some() {
                                return Err(serde::de::Error::duplicate_field("detail"));
                            }
                            detail__ = Some(map_.next_value()?);
                        }
                        GeneratedField::WorkerId => {
                            if worker_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("workerId"));
                            }
                            worker_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Round => {
                            if round__.is_some() {
                                return Err(serde::de::Error::duplicate_field("round"));
                            }
                            round__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::MaxRounds => {
                            if max_rounds__.is_some() {
                                return Err(serde::de::Error::duplicate_field("maxRounds"));
                            }
                            max_rounds__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                    }
                }
                Ok(RunStatusChanged {
                    status: status__.unwrap_or_default(),
                    detail: detail__.unwrap_or_default(),
                    worker_id: worker_id__.unwrap_or_default(),
                    round: round__.unwrap_or_default(),
                    max_rounds: max_rounds__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.RunStatusChanged", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for SandboxPolicy {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.enabled {
            len += 1;
        }
        if self.allow_network {
            len += 1;
        }
        if !self.extra_writable_paths.is_empty() {
            len += 1;
        }
        if !self.protected_write_paths.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.SandboxPolicy", len)?;
        if self.enabled {
            struct_ser.serialize_field("enabled", &self.enabled)?;
        }
        if self.allow_network {
            struct_ser.serialize_field("allowNetwork", &self.allow_network)?;
        }
        if !self.extra_writable_paths.is_empty() {
            struct_ser.serialize_field("extraWritablePaths", &self.extra_writable_paths)?;
        }
        if !self.protected_write_paths.is_empty() {
            struct_ser.serialize_field("protectedWritePaths", &self.protected_write_paths)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for SandboxPolicy {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "enabled",
            "allow_network",
            "allowNetwork",
            "extra_writable_paths",
            "extraWritablePaths",
            "protected_write_paths",
            "protectedWritePaths",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Enabled,
            AllowNetwork,
            ExtraWritablePaths,
            ProtectedWritePaths,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "enabled" => Ok(GeneratedField::Enabled),
                            "allowNetwork" | "allow_network" => Ok(GeneratedField::AllowNetwork),
                            "extraWritablePaths" | "extra_writable_paths" => Ok(GeneratedField::ExtraWritablePaths),
                            "protectedWritePaths" | "protected_write_paths" => Ok(GeneratedField::ProtectedWritePaths),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = SandboxPolicy;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.SandboxPolicy")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<SandboxPolicy, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut enabled__ = None;
                let mut allow_network__ = None;
                let mut extra_writable_paths__ = None;
                let mut protected_write_paths__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Enabled => {
                            if enabled__.is_some() {
                                return Err(serde::de::Error::duplicate_field("enabled"));
                            }
                            enabled__ = Some(map_.next_value()?);
                        }
                        GeneratedField::AllowNetwork => {
                            if allow_network__.is_some() {
                                return Err(serde::de::Error::duplicate_field("allowNetwork"));
                            }
                            allow_network__ = Some(map_.next_value()?);
                        }
                        GeneratedField::ExtraWritablePaths => {
                            if extra_writable_paths__.is_some() {
                                return Err(serde::de::Error::duplicate_field("extraWritablePaths"));
                            }
                            extra_writable_paths__ = Some(map_.next_value()?);
                        }
                        GeneratedField::ProtectedWritePaths => {
                            if protected_write_paths__.is_some() {
                                return Err(serde::de::Error::duplicate_field("protectedWritePaths"));
                            }
                            protected_write_paths__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(SandboxPolicy {
                    enabled: enabled__.unwrap_or_default(),
                    allow_network: allow_network__.unwrap_or_default(),
                    extra_writable_paths: extra_writable_paths__.unwrap_or_default(),
                    protected_write_paths: protected_write_paths__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.SandboxPolicy", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for SessionDetail {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.summary.is_some() {
            len += 1;
        }
        if !self.messages.is_empty() {
            len += 1;
        }
        if !self.todos.is_empty() {
            len += 1;
        }
        if !self.latest_diff_patch.is_empty() {
            len += 1;
        }
        if !self.usage_records.is_empty() {
            len += 1;
        }
        if !self.file_changes.is_empty() {
            len += 1;
        }
        if !self.pending_interrupts.is_empty() {
            len += 1;
        }
        if self.mcp_discovery.is_some() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.SessionDetail", len)?;
        if let Some(v) = self.summary.as_ref() {
            struct_ser.serialize_field("summary", v)?;
        }
        if !self.messages.is_empty() {
            struct_ser.serialize_field("messages", &self.messages)?;
        }
        if !self.todos.is_empty() {
            struct_ser.serialize_field("todos", &self.todos)?;
        }
        if !self.latest_diff_patch.is_empty() {
            struct_ser.serialize_field("latestDiffPatch", &self.latest_diff_patch)?;
        }
        if !self.usage_records.is_empty() {
            struct_ser.serialize_field("usageRecords", &self.usage_records)?;
        }
        if !self.file_changes.is_empty() {
            struct_ser.serialize_field("fileChanges", &self.file_changes)?;
        }
        if !self.pending_interrupts.is_empty() {
            struct_ser.serialize_field("pendingInterrupts", &self.pending_interrupts)?;
        }
        if let Some(v) = self.mcp_discovery.as_ref() {
            struct_ser.serialize_field("mcpDiscovery", v)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for SessionDetail {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "summary",
            "messages",
            "todos",
            "latest_diff_patch",
            "latestDiffPatch",
            "usage_records",
            "usageRecords",
            "file_changes",
            "fileChanges",
            "pending_interrupts",
            "pendingInterrupts",
            "mcp_discovery",
            "mcpDiscovery",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Summary,
            Messages,
            Todos,
            LatestDiffPatch,
            UsageRecords,
            FileChanges,
            PendingInterrupts,
            McpDiscovery,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "summary" => Ok(GeneratedField::Summary),
                            "messages" => Ok(GeneratedField::Messages),
                            "todos" => Ok(GeneratedField::Todos),
                            "latestDiffPatch" | "latest_diff_patch" => Ok(GeneratedField::LatestDiffPatch),
                            "usageRecords" | "usage_records" => Ok(GeneratedField::UsageRecords),
                            "fileChanges" | "file_changes" => Ok(GeneratedField::FileChanges),
                            "pendingInterrupts" | "pending_interrupts" => Ok(GeneratedField::PendingInterrupts),
                            "mcpDiscovery" | "mcp_discovery" => Ok(GeneratedField::McpDiscovery),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = SessionDetail;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.SessionDetail")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<SessionDetail, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut summary__ = None;
                let mut messages__ = None;
                let mut todos__ = None;
                let mut latest_diff_patch__ = None;
                let mut usage_records__ = None;
                let mut file_changes__ = None;
                let mut pending_interrupts__ = None;
                let mut mcp_discovery__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Summary => {
                            if summary__.is_some() {
                                return Err(serde::de::Error::duplicate_field("summary"));
                            }
                            summary__ = map_.next_value()?;
                        }
                        GeneratedField::Messages => {
                            if messages__.is_some() {
                                return Err(serde::de::Error::duplicate_field("messages"));
                            }
                            messages__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Todos => {
                            if todos__.is_some() {
                                return Err(serde::de::Error::duplicate_field("todos"));
                            }
                            todos__ = Some(map_.next_value()?);
                        }
                        GeneratedField::LatestDiffPatch => {
                            if latest_diff_patch__.is_some() {
                                return Err(serde::de::Error::duplicate_field("latestDiffPatch"));
                            }
                            latest_diff_patch__ = Some(map_.next_value()?);
                        }
                        GeneratedField::UsageRecords => {
                            if usage_records__.is_some() {
                                return Err(serde::de::Error::duplicate_field("usageRecords"));
                            }
                            usage_records__ = Some(map_.next_value()?);
                        }
                        GeneratedField::FileChanges => {
                            if file_changes__.is_some() {
                                return Err(serde::de::Error::duplicate_field("fileChanges"));
                            }
                            file_changes__ = Some(map_.next_value()?);
                        }
                        GeneratedField::PendingInterrupts => {
                            if pending_interrupts__.is_some() {
                                return Err(serde::de::Error::duplicate_field("pendingInterrupts"));
                            }
                            pending_interrupts__ = Some(map_.next_value()?);
                        }
                        GeneratedField::McpDiscovery => {
                            if mcp_discovery__.is_some() {
                                return Err(serde::de::Error::duplicate_field("mcpDiscovery"));
                            }
                            mcp_discovery__ = map_.next_value()?;
                        }
                    }
                }
                Ok(SessionDetail {
                    summary: summary__,
                    messages: messages__.unwrap_or_default(),
                    todos: todos__.unwrap_or_default(),
                    latest_diff_patch: latest_diff_patch__.unwrap_or_default(),
                    usage_records: usage_records__.unwrap_or_default(),
                    file_changes: file_changes__.unwrap_or_default(),
                    pending_interrupts: pending_interrupts__.unwrap_or_default(),
                    mcp_discovery: mcp_discovery__,
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.SessionDetail", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for SessionSummary {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.id.is_empty() {
            len += 1;
        }
        if !self.project_id.is_empty() {
            len += 1;
        }
        if !self.title.is_empty() {
            len += 1;
        }
        if !self.active_run_id.is_empty() {
            len += 1;
        }
        if self.last_run_status != 0 {
            len += 1;
        }
        if self.message_count != 0 {
            len += 1;
        }
        if !self.warm_worker_id.is_empty() {
            len += 1;
        }
        if self.created_at_unix_ms != 0 {
            len += 1;
        }
        if self.updated_at_unix_ms != 0 {
            len += 1;
        }
        if self.last_pause_reason != 0 {
            len += 1;
        }
        if !self.last_pause_detail.is_empty() {
            len += 1;
        }
        if !self.last_goal_unverified_reason.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.SessionSummary", len)?;
        if !self.id.is_empty() {
            struct_ser.serialize_field("id", &self.id)?;
        }
        if !self.project_id.is_empty() {
            struct_ser.serialize_field("projectId", &self.project_id)?;
        }
        if !self.title.is_empty() {
            struct_ser.serialize_field("title", &self.title)?;
        }
        if !self.active_run_id.is_empty() {
            struct_ser.serialize_field("activeRunId", &self.active_run_id)?;
        }
        if self.last_run_status != 0 {
            let v = RunStatus::try_from(self.last_run_status)
                .map_err(|_| serde::ser::Error::custom(format!("Invalid variant {}", self.last_run_status)))?;
            struct_ser.serialize_field("lastRunStatus", &v)?;
        }
        if self.message_count != 0 {
            struct_ser.serialize_field("messageCount", &self.message_count)?;
        }
        if !self.warm_worker_id.is_empty() {
            struct_ser.serialize_field("warmWorkerId", &self.warm_worker_id)?;
        }
        if self.created_at_unix_ms != 0 {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("createdAtUnixMs", ToString::to_string(&self.created_at_unix_ms).as_str())?;
        }
        if self.updated_at_unix_ms != 0 {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("updatedAtUnixMs", ToString::to_string(&self.updated_at_unix_ms).as_str())?;
        }
        if self.last_pause_reason != 0 {
            let v = PauseReason::try_from(self.last_pause_reason)
                .map_err(|_| serde::ser::Error::custom(format!("Invalid variant {}", self.last_pause_reason)))?;
            struct_ser.serialize_field("lastPauseReason", &v)?;
        }
        if !self.last_pause_detail.is_empty() {
            struct_ser.serialize_field("lastPauseDetail", &self.last_pause_detail)?;
        }
        if !self.last_goal_unverified_reason.is_empty() {
            struct_ser.serialize_field("lastGoalUnverifiedReason", &self.last_goal_unverified_reason)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for SessionSummary {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "id",
            "project_id",
            "projectId",
            "title",
            "active_run_id",
            "activeRunId",
            "last_run_status",
            "lastRunStatus",
            "message_count",
            "messageCount",
            "warm_worker_id",
            "warmWorkerId",
            "created_at_unix_ms",
            "createdAtUnixMs",
            "updated_at_unix_ms",
            "updatedAtUnixMs",
            "last_pause_reason",
            "lastPauseReason",
            "last_pause_detail",
            "lastPauseDetail",
            "last_goal_unverified_reason",
            "lastGoalUnverifiedReason",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Id,
            ProjectId,
            Title,
            ActiveRunId,
            LastRunStatus,
            MessageCount,
            WarmWorkerId,
            CreatedAtUnixMs,
            UpdatedAtUnixMs,
            LastPauseReason,
            LastPauseDetail,
            LastGoalUnverifiedReason,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "id" => Ok(GeneratedField::Id),
                            "projectId" | "project_id" => Ok(GeneratedField::ProjectId),
                            "title" => Ok(GeneratedField::Title),
                            "activeRunId" | "active_run_id" => Ok(GeneratedField::ActiveRunId),
                            "lastRunStatus" | "last_run_status" => Ok(GeneratedField::LastRunStatus),
                            "messageCount" | "message_count" => Ok(GeneratedField::MessageCount),
                            "warmWorkerId" | "warm_worker_id" => Ok(GeneratedField::WarmWorkerId),
                            "createdAtUnixMs" | "created_at_unix_ms" => Ok(GeneratedField::CreatedAtUnixMs),
                            "updatedAtUnixMs" | "updated_at_unix_ms" => Ok(GeneratedField::UpdatedAtUnixMs),
                            "lastPauseReason" | "last_pause_reason" => Ok(GeneratedField::LastPauseReason),
                            "lastPauseDetail" | "last_pause_detail" => Ok(GeneratedField::LastPauseDetail),
                            "lastGoalUnverifiedReason" | "last_goal_unverified_reason" => Ok(GeneratedField::LastGoalUnverifiedReason),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = SessionSummary;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.SessionSummary")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<SessionSummary, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut id__ = None;
                let mut project_id__ = None;
                let mut title__ = None;
                let mut active_run_id__ = None;
                let mut last_run_status__ = None;
                let mut message_count__ = None;
                let mut warm_worker_id__ = None;
                let mut created_at_unix_ms__ = None;
                let mut updated_at_unix_ms__ = None;
                let mut last_pause_reason__ = None;
                let mut last_pause_detail__ = None;
                let mut last_goal_unverified_reason__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Id => {
                            if id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("id"));
                            }
                            id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::ProjectId => {
                            if project_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("projectId"));
                            }
                            project_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Title => {
                            if title__.is_some() {
                                return Err(serde::de::Error::duplicate_field("title"));
                            }
                            title__ = Some(map_.next_value()?);
                        }
                        GeneratedField::ActiveRunId => {
                            if active_run_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("activeRunId"));
                            }
                            active_run_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::LastRunStatus => {
                            if last_run_status__.is_some() {
                                return Err(serde::de::Error::duplicate_field("lastRunStatus"));
                            }
                            last_run_status__ = Some(map_.next_value::<RunStatus>()? as i32);
                        }
                        GeneratedField::MessageCount => {
                            if message_count__.is_some() {
                                return Err(serde::de::Error::duplicate_field("messageCount"));
                            }
                            message_count__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::WarmWorkerId => {
                            if warm_worker_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("warmWorkerId"));
                            }
                            warm_worker_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::CreatedAtUnixMs => {
                            if created_at_unix_ms__.is_some() {
                                return Err(serde::de::Error::duplicate_field("createdAtUnixMs"));
                            }
                            created_at_unix_ms__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::UpdatedAtUnixMs => {
                            if updated_at_unix_ms__.is_some() {
                                return Err(serde::de::Error::duplicate_field("updatedAtUnixMs"));
                            }
                            updated_at_unix_ms__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::LastPauseReason => {
                            if last_pause_reason__.is_some() {
                                return Err(serde::de::Error::duplicate_field("lastPauseReason"));
                            }
                            last_pause_reason__ = Some(map_.next_value::<PauseReason>()? as i32);
                        }
                        GeneratedField::LastPauseDetail => {
                            if last_pause_detail__.is_some() {
                                return Err(serde::de::Error::duplicate_field("lastPauseDetail"));
                            }
                            last_pause_detail__ = Some(map_.next_value()?);
                        }
                        GeneratedField::LastGoalUnverifiedReason => {
                            if last_goal_unverified_reason__.is_some() {
                                return Err(serde::de::Error::duplicate_field("lastGoalUnverifiedReason"));
                            }
                            last_goal_unverified_reason__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(SessionSummary {
                    id: id__.unwrap_or_default(),
                    project_id: project_id__.unwrap_or_default(),
                    title: title__.unwrap_or_default(),
                    active_run_id: active_run_id__.unwrap_or_default(),
                    last_run_status: last_run_status__.unwrap_or_default(),
                    message_count: message_count__.unwrap_or_default(),
                    warm_worker_id: warm_worker_id__.unwrap_or_default(),
                    created_at_unix_ms: created_at_unix_ms__.unwrap_or_default(),
                    updated_at_unix_ms: updated_at_unix_ms__.unwrap_or_default(),
                    last_pause_reason: last_pause_reason__.unwrap_or_default(),
                    last_pause_detail: last_pause_detail__.unwrap_or_default(),
                    last_goal_unverified_reason: last_goal_unverified_reason__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.SessionSummary", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ShellHookSpec {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.stage != 0 {
            len += 1;
        }
        if !self.matcher.is_empty() {
            len += 1;
        }
        if !self.command.is_empty() {
            len += 1;
        }
        if self.timeout_sec != 0 {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.ShellHookSpec", len)?;
        if self.stage != 0 {
            let v = HookStage::try_from(self.stage)
                .map_err(|_| serde::ser::Error::custom(format!("Invalid variant {}", self.stage)))?;
            struct_ser.serialize_field("stage", &v)?;
        }
        if !self.matcher.is_empty() {
            struct_ser.serialize_field("matcher", &self.matcher)?;
        }
        if !self.command.is_empty() {
            struct_ser.serialize_field("command", &self.command)?;
        }
        if self.timeout_sec != 0 {
            struct_ser.serialize_field("timeoutSec", &self.timeout_sec)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ShellHookSpec {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "stage",
            "matcher",
            "command",
            "timeout_sec",
            "timeoutSec",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Stage,
            Matcher,
            Command,
            TimeoutSec,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "stage" => Ok(GeneratedField::Stage),
                            "matcher" => Ok(GeneratedField::Matcher),
                            "command" => Ok(GeneratedField::Command),
                            "timeoutSec" | "timeout_sec" => Ok(GeneratedField::TimeoutSec),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ShellHookSpec;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ShellHookSpec")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ShellHookSpec, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut stage__ = None;
                let mut matcher__ = None;
                let mut command__ = None;
                let mut timeout_sec__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Stage => {
                            if stage__.is_some() {
                                return Err(serde::de::Error::duplicate_field("stage"));
                            }
                            stage__ = Some(map_.next_value::<HookStage>()? as i32);
                        }
                        GeneratedField::Matcher => {
                            if matcher__.is_some() {
                                return Err(serde::de::Error::duplicate_field("matcher"));
                            }
                            matcher__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Command => {
                            if command__.is_some() {
                                return Err(serde::de::Error::duplicate_field("command"));
                            }
                            command__ = Some(map_.next_value()?);
                        }
                        GeneratedField::TimeoutSec => {
                            if timeout_sec__.is_some() {
                                return Err(serde::de::Error::duplicate_field("timeoutSec"));
                            }
                            timeout_sec__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                    }
                }
                Ok(ShellHookSpec {
                    stage: stage__.unwrap_or_default(),
                    matcher: matcher__.unwrap_or_default(),
                    command: command__.unwrap_or_default(),
                    timeout_sec: timeout_sec__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ShellHookSpec", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for SignOutChatGptOAuthRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.profile_id.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.SignOutChatGptOAuthRequest", len)?;
        if !self.profile_id.is_empty() {
            struct_ser.serialize_field("profileId", &self.profile_id)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for SignOutChatGptOAuthRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "profile_id",
            "profileId",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            ProfileId,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "profileId" | "profile_id" => Ok(GeneratedField::ProfileId),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = SignOutChatGptOAuthRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.SignOutChatGptOAuthRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<SignOutChatGptOAuthRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut profile_id__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::ProfileId => {
                            if profile_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("profileId"));
                            }
                            profile_id__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(SignOutChatGptOAuthRequest {
                    profile_id: profile_id__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.SignOutChatGptOAuthRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for SignOutChatGptOAuthResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.profile.is_some() {
            len += 1;
        }
        if self.remote_revoked {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.SignOutChatGptOAuthResponse", len)?;
        if let Some(v) = self.profile.as_ref() {
            struct_ser.serialize_field("profile", v)?;
        }
        if self.remote_revoked {
            struct_ser.serialize_field("remoteRevoked", &self.remote_revoked)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for SignOutChatGptOAuthResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "profile",
            "remote_revoked",
            "remoteRevoked",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Profile,
            RemoteRevoked,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "profile" => Ok(GeneratedField::Profile),
                            "remoteRevoked" | "remote_revoked" => Ok(GeneratedField::RemoteRevoked),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = SignOutChatGptOAuthResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.SignOutChatGptOAuthResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<SignOutChatGptOAuthResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut profile__ = None;
                let mut remote_revoked__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Profile => {
                            if profile__.is_some() {
                                return Err(serde::de::Error::duplicate_field("profile"));
                            }
                            profile__ = map_.next_value()?;
                        }
                        GeneratedField::RemoteRevoked => {
                            if remote_revoked__.is_some() {
                                return Err(serde::de::Error::duplicate_field("remoteRevoked"));
                            }
                            remote_revoked__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(SignOutChatGptOAuthResponse {
                    profile: profile__,
                    remote_revoked: remote_revoked__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.SignOutChatGptOAuthResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for SkillBundle {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.id.is_empty() {
            len += 1;
        }
        if !self.scope.is_empty() {
            len += 1;
        }
        if !self.name.is_empty() {
            len += 1;
        }
        if !self.description.is_empty() {
            len += 1;
        }
        if !self.skill_md.is_empty() {
            len += 1;
        }
        if !self.bundled_files.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.SkillBundle", len)?;
        if !self.id.is_empty() {
            struct_ser.serialize_field("id", &self.id)?;
        }
        if !self.scope.is_empty() {
            struct_ser.serialize_field("scope", &self.scope)?;
        }
        if !self.name.is_empty() {
            struct_ser.serialize_field("name", &self.name)?;
        }
        if !self.description.is_empty() {
            struct_ser.serialize_field("description", &self.description)?;
        }
        if !self.skill_md.is_empty() {
            struct_ser.serialize_field("skillMd", &self.skill_md)?;
        }
        if !self.bundled_files.is_empty() {
            struct_ser.serialize_field("bundledFiles", &self.bundled_files)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for SkillBundle {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "id",
            "scope",
            "name",
            "description",
            "skill_md",
            "skillMd",
            "bundled_files",
            "bundledFiles",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Id,
            Scope,
            Name,
            Description,
            SkillMd,
            BundledFiles,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "id" => Ok(GeneratedField::Id),
                            "scope" => Ok(GeneratedField::Scope),
                            "name" => Ok(GeneratedField::Name),
                            "description" => Ok(GeneratedField::Description),
                            "skillMd" | "skill_md" => Ok(GeneratedField::SkillMd),
                            "bundledFiles" | "bundled_files" => Ok(GeneratedField::BundledFiles),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = SkillBundle;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.SkillBundle")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<SkillBundle, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut id__ = None;
                let mut scope__ = None;
                let mut name__ = None;
                let mut description__ = None;
                let mut skill_md__ = None;
                let mut bundled_files__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Id => {
                            if id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("id"));
                            }
                            id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Scope => {
                            if scope__.is_some() {
                                return Err(serde::de::Error::duplicate_field("scope"));
                            }
                            scope__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Name => {
                            if name__.is_some() {
                                return Err(serde::de::Error::duplicate_field("name"));
                            }
                            name__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Description => {
                            if description__.is_some() {
                                return Err(serde::de::Error::duplicate_field("description"));
                            }
                            description__ = Some(map_.next_value()?);
                        }
                        GeneratedField::SkillMd => {
                            if skill_md__.is_some() {
                                return Err(serde::de::Error::duplicate_field("skillMd"));
                            }
                            skill_md__ = Some(map_.next_value()?);
                        }
                        GeneratedField::BundledFiles => {
                            if bundled_files__.is_some() {
                                return Err(serde::de::Error::duplicate_field("bundledFiles"));
                            }
                            bundled_files__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(SkillBundle {
                    id: id__.unwrap_or_default(),
                    scope: scope__.unwrap_or_default(),
                    name: name__.unwrap_or_default(),
                    description: description__.unwrap_or_default(),
                    skill_md: skill_md__.unwrap_or_default(),
                    bundled_files: bundled_files__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.SkillBundle", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for SkillFile {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.rel_path.is_empty() {
            len += 1;
        }
        if !self.content.is_empty() {
            len += 1;
        }
        if self.executable {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.SkillFile", len)?;
        if !self.rel_path.is_empty() {
            struct_ser.serialize_field("relPath", &self.rel_path)?;
        }
        if !self.content.is_empty() {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("content", pbjson::private::base64::encode(&self.content).as_str())?;
        }
        if self.executable {
            struct_ser.serialize_field("executable", &self.executable)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for SkillFile {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "rel_path",
            "relPath",
            "content",
            "executable",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            RelPath,
            Content,
            Executable,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "relPath" | "rel_path" => Ok(GeneratedField::RelPath),
                            "content" => Ok(GeneratedField::Content),
                            "executable" => Ok(GeneratedField::Executable),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = SkillFile;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.SkillFile")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<SkillFile, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut rel_path__ = None;
                let mut content__ = None;
                let mut executable__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::RelPath => {
                            if rel_path__.is_some() {
                                return Err(serde::de::Error::duplicate_field("relPath"));
                            }
                            rel_path__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Content => {
                            if content__.is_some() {
                                return Err(serde::de::Error::duplicate_field("content"));
                            }
                            content__ = 
                                Some(map_.next_value::<::pbjson::private::BytesDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::Executable => {
                            if executable__.is_some() {
                                return Err(serde::de::Error::duplicate_field("executable"));
                            }
                            executable__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(SkillFile {
                    rel_path: rel_path__.unwrap_or_default(),
                    content: content__.unwrap_or_default(),
                    executable: executable__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.SkillFile", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for SshHostConfig {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.id.is_empty() {
            len += 1;
        }
        if !self.name.is_empty() {
            len += 1;
        }
        if !self.host.is_empty() {
            len += 1;
        }
        if self.port != 0 {
            len += 1;
        }
        if !self.username.is_empty() {
            len += 1;
        }
        if self.has_private_key {
            len += 1;
        }
        if !self.labels.is_empty() {
            len += 1;
        }
        if self.max_concurrency != 0 {
            len += 1;
        }
        if !self.detected_os.is_empty() {
            len += 1;
        }
        if !self.detected_arch.is_empty() {
            len += 1;
        }
        if !self.deploy_status.is_empty() {
            len += 1;
        }
        if self.last_deployed_unix_ms != 0 {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.SshHostConfig", len)?;
        if !self.id.is_empty() {
            struct_ser.serialize_field("id", &self.id)?;
        }
        if !self.name.is_empty() {
            struct_ser.serialize_field("name", &self.name)?;
        }
        if !self.host.is_empty() {
            struct_ser.serialize_field("host", &self.host)?;
        }
        if self.port != 0 {
            struct_ser.serialize_field("port", &self.port)?;
        }
        if !self.username.is_empty() {
            struct_ser.serialize_field("username", &self.username)?;
        }
        if self.has_private_key {
            struct_ser.serialize_field("hasPrivateKey", &self.has_private_key)?;
        }
        if !self.labels.is_empty() {
            struct_ser.serialize_field("labels", &self.labels)?;
        }
        if self.max_concurrency != 0 {
            struct_ser.serialize_field("maxConcurrency", &self.max_concurrency)?;
        }
        if !self.detected_os.is_empty() {
            struct_ser.serialize_field("detectedOs", &self.detected_os)?;
        }
        if !self.detected_arch.is_empty() {
            struct_ser.serialize_field("detectedArch", &self.detected_arch)?;
        }
        if !self.deploy_status.is_empty() {
            struct_ser.serialize_field("deployStatus", &self.deploy_status)?;
        }
        if self.last_deployed_unix_ms != 0 {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("lastDeployedUnixMs", ToString::to_string(&self.last_deployed_unix_ms).as_str())?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for SshHostConfig {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "id",
            "name",
            "host",
            "port",
            "username",
            "has_private_key",
            "hasPrivateKey",
            "labels",
            "max_concurrency",
            "maxConcurrency",
            "detected_os",
            "detectedOs",
            "detected_arch",
            "detectedArch",
            "deploy_status",
            "deployStatus",
            "last_deployed_unix_ms",
            "lastDeployedUnixMs",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Id,
            Name,
            Host,
            Port,
            Username,
            HasPrivateKey,
            Labels,
            MaxConcurrency,
            DetectedOs,
            DetectedArch,
            DeployStatus,
            LastDeployedUnixMs,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "id" => Ok(GeneratedField::Id),
                            "name" => Ok(GeneratedField::Name),
                            "host" => Ok(GeneratedField::Host),
                            "port" => Ok(GeneratedField::Port),
                            "username" => Ok(GeneratedField::Username),
                            "hasPrivateKey" | "has_private_key" => Ok(GeneratedField::HasPrivateKey),
                            "labels" => Ok(GeneratedField::Labels),
                            "maxConcurrency" | "max_concurrency" => Ok(GeneratedField::MaxConcurrency),
                            "detectedOs" | "detected_os" => Ok(GeneratedField::DetectedOs),
                            "detectedArch" | "detected_arch" => Ok(GeneratedField::DetectedArch),
                            "deployStatus" | "deploy_status" => Ok(GeneratedField::DeployStatus),
                            "lastDeployedUnixMs" | "last_deployed_unix_ms" => Ok(GeneratedField::LastDeployedUnixMs),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = SshHostConfig;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.SshHostConfig")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<SshHostConfig, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut id__ = None;
                let mut name__ = None;
                let mut host__ = None;
                let mut port__ = None;
                let mut username__ = None;
                let mut has_private_key__ = None;
                let mut labels__ = None;
                let mut max_concurrency__ = None;
                let mut detected_os__ = None;
                let mut detected_arch__ = None;
                let mut deploy_status__ = None;
                let mut last_deployed_unix_ms__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Id => {
                            if id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("id"));
                            }
                            id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Name => {
                            if name__.is_some() {
                                return Err(serde::de::Error::duplicate_field("name"));
                            }
                            name__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Host => {
                            if host__.is_some() {
                                return Err(serde::de::Error::duplicate_field("host"));
                            }
                            host__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Port => {
                            if port__.is_some() {
                                return Err(serde::de::Error::duplicate_field("port"));
                            }
                            port__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::Username => {
                            if username__.is_some() {
                                return Err(serde::de::Error::duplicate_field("username"));
                            }
                            username__ = Some(map_.next_value()?);
                        }
                        GeneratedField::HasPrivateKey => {
                            if has_private_key__.is_some() {
                                return Err(serde::de::Error::duplicate_field("hasPrivateKey"));
                            }
                            has_private_key__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Labels => {
                            if labels__.is_some() {
                                return Err(serde::de::Error::duplicate_field("labels"));
                            }
                            labels__ = Some(
                                map_.next_value::<std::collections::HashMap<_, _>>()?
                            );
                        }
                        GeneratedField::MaxConcurrency => {
                            if max_concurrency__.is_some() {
                                return Err(serde::de::Error::duplicate_field("maxConcurrency"));
                            }
                            max_concurrency__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::DetectedOs => {
                            if detected_os__.is_some() {
                                return Err(serde::de::Error::duplicate_field("detectedOs"));
                            }
                            detected_os__ = Some(map_.next_value()?);
                        }
                        GeneratedField::DetectedArch => {
                            if detected_arch__.is_some() {
                                return Err(serde::de::Error::duplicate_field("detectedArch"));
                            }
                            detected_arch__ = Some(map_.next_value()?);
                        }
                        GeneratedField::DeployStatus => {
                            if deploy_status__.is_some() {
                                return Err(serde::de::Error::duplicate_field("deployStatus"));
                            }
                            deploy_status__ = Some(map_.next_value()?);
                        }
                        GeneratedField::LastDeployedUnixMs => {
                            if last_deployed_unix_ms__.is_some() {
                                return Err(serde::de::Error::duplicate_field("lastDeployedUnixMs"));
                            }
                            last_deployed_unix_ms__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                    }
                }
                Ok(SshHostConfig {
                    id: id__.unwrap_or_default(),
                    name: name__.unwrap_or_default(),
                    host: host__.unwrap_or_default(),
                    port: port__.unwrap_or_default(),
                    username: username__.unwrap_or_default(),
                    has_private_key: has_private_key__.unwrap_or_default(),
                    labels: labels__.unwrap_or_default(),
                    max_concurrency: max_concurrency__.unwrap_or_default(),
                    detected_os: detected_os__.unwrap_or_default(),
                    detected_arch: detected_arch__.unwrap_or_default(),
                    deploy_status: deploy_status__.unwrap_or_default(),
                    last_deployed_unix_ms: last_deployed_unix_ms__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.SshHostConfig", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for StartChatGptOAuthRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.profile_id.is_empty() {
            len += 1;
        }
        if !self.redirect_uri.is_empty() {
            len += 1;
        }
        if self.force_consent {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.StartChatGptOAuthRequest", len)?;
        if !self.profile_id.is_empty() {
            struct_ser.serialize_field("profileId", &self.profile_id)?;
        }
        if !self.redirect_uri.is_empty() {
            struct_ser.serialize_field("redirectUri", &self.redirect_uri)?;
        }
        if self.force_consent {
            struct_ser.serialize_field("forceConsent", &self.force_consent)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for StartChatGptOAuthRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "profile_id",
            "profileId",
            "redirect_uri",
            "redirectUri",
            "force_consent",
            "forceConsent",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            ProfileId,
            RedirectUri,
            ForceConsent,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "profileId" | "profile_id" => Ok(GeneratedField::ProfileId),
                            "redirectUri" | "redirect_uri" => Ok(GeneratedField::RedirectUri),
                            "forceConsent" | "force_consent" => Ok(GeneratedField::ForceConsent),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = StartChatGptOAuthRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.StartChatGptOAuthRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<StartChatGptOAuthRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut profile_id__ = None;
                let mut redirect_uri__ = None;
                let mut force_consent__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::ProfileId => {
                            if profile_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("profileId"));
                            }
                            profile_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::RedirectUri => {
                            if redirect_uri__.is_some() {
                                return Err(serde::de::Error::duplicate_field("redirectUri"));
                            }
                            redirect_uri__ = Some(map_.next_value()?);
                        }
                        GeneratedField::ForceConsent => {
                            if force_consent__.is_some() {
                                return Err(serde::de::Error::duplicate_field("forceConsent"));
                            }
                            force_consent__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(StartChatGptOAuthRequest {
                    profile_id: profile_id__.unwrap_or_default(),
                    redirect_uri: redirect_uri__.unwrap_or_default(),
                    force_consent: force_consent__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.StartChatGptOAuthRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for StartChatGptOAuthResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.authorize_url.is_empty() {
            len += 1;
        }
        if !self.state.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.StartChatGptOAuthResponse", len)?;
        if !self.authorize_url.is_empty() {
            struct_ser.serialize_field("authorizeUrl", &self.authorize_url)?;
        }
        if !self.state.is_empty() {
            struct_ser.serialize_field("state", &self.state)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for StartChatGptOAuthResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "authorize_url",
            "authorizeUrl",
            "state",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            AuthorizeUrl,
            State,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "authorizeUrl" | "authorize_url" => Ok(GeneratedField::AuthorizeUrl),
                            "state" => Ok(GeneratedField::State),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = StartChatGptOAuthResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.StartChatGptOAuthResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<StartChatGptOAuthResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut authorize_url__ = None;
                let mut state__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::AuthorizeUrl => {
                            if authorize_url__.is_some() {
                                return Err(serde::de::Error::duplicate_field("authorizeUrl"));
                            }
                            authorize_url__ = Some(map_.next_value()?);
                        }
                        GeneratedField::State => {
                            if state__.is_some() {
                                return Err(serde::de::Error::duplicate_field("state"));
                            }
                            state__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(StartChatGptOAuthResponse {
                    authorize_url: authorize_url__.unwrap_or_default(),
                    state: state__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.StartChatGptOAuthResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for StartGitHubAppInstallRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.redirect_uri.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.StartGitHubAppInstallRequest", len)?;
        if !self.redirect_uri.is_empty() {
            struct_ser.serialize_field("redirectUri", &self.redirect_uri)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for StartGitHubAppInstallRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "redirect_uri",
            "redirectUri",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            RedirectUri,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "redirectUri" | "redirect_uri" => Ok(GeneratedField::RedirectUri),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = StartGitHubAppInstallRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.StartGitHubAppInstallRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<StartGitHubAppInstallRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut redirect_uri__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::RedirectUri => {
                            if redirect_uri__.is_some() {
                                return Err(serde::de::Error::duplicate_field("redirectUri"));
                            }
                            redirect_uri__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(StartGitHubAppInstallRequest {
                    redirect_uri: redirect_uri__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.StartGitHubAppInstallRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for StartGitHubAppInstallResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.install_url.is_empty() {
            len += 1;
        }
        if !self.state.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.StartGitHubAppInstallResponse", len)?;
        if !self.install_url.is_empty() {
            struct_ser.serialize_field("installUrl", &self.install_url)?;
        }
        if !self.state.is_empty() {
            struct_ser.serialize_field("state", &self.state)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for StartGitHubAppInstallResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "install_url",
            "installUrl",
            "state",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            InstallUrl,
            State,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "installUrl" | "install_url" => Ok(GeneratedField::InstallUrl),
                            "state" => Ok(GeneratedField::State),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = StartGitHubAppInstallResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.StartGitHubAppInstallResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<StartGitHubAppInstallResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut install_url__ = None;
                let mut state__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::InstallUrl => {
                            if install_url__.is_some() {
                                return Err(serde::de::Error::duplicate_field("installUrl"));
                            }
                            install_url__ = Some(map_.next_value()?);
                        }
                        GeneratedField::State => {
                            if state__.is_some() {
                                return Err(serde::de::Error::duplicate_field("state"));
                            }
                            state__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(StartGitHubAppInstallResponse {
                    install_url: install_url__.unwrap_or_default(),
                    state: state__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.StartGitHubAppInstallResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for StdioMcp {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.command.is_empty() {
            len += 1;
        }
        if !self.args.is_empty() {
            len += 1;
        }
        if !self.env.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.StdioMcp", len)?;
        if !self.command.is_empty() {
            struct_ser.serialize_field("command", &self.command)?;
        }
        if !self.args.is_empty() {
            struct_ser.serialize_field("args", &self.args)?;
        }
        if !self.env.is_empty() {
            struct_ser.serialize_field("env", &self.env)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for StdioMcp {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "command",
            "args",
            "env",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Command,
            Args,
            Env,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "command" => Ok(GeneratedField::Command),
                            "args" => Ok(GeneratedField::Args),
                            "env" => Ok(GeneratedField::Env),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = StdioMcp;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.StdioMcp")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<StdioMcp, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut command__ = None;
                let mut args__ = None;
                let mut env__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Command => {
                            if command__.is_some() {
                                return Err(serde::de::Error::duplicate_field("command"));
                            }
                            command__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Args => {
                            if args__.is_some() {
                                return Err(serde::de::Error::duplicate_field("args"));
                            }
                            args__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Env => {
                            if env__.is_some() {
                                return Err(serde::de::Error::duplicate_field("env"));
                            }
                            env__ = Some(
                                map_.next_value::<std::collections::HashMap<_, _>>()?
                            );
                        }
                    }
                }
                Ok(StdioMcp {
                    command: command__.unwrap_or_default(),
                    args: args__.unwrap_or_default(),
                    env: env__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.StdioMcp", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for StreamDelta {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.message_id.is_empty() {
            len += 1;
        }
        if self.delta.is_some() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.StreamDelta", len)?;
        if !self.message_id.is_empty() {
            struct_ser.serialize_field("messageId", &self.message_id)?;
        }
        if let Some(v) = self.delta.as_ref() {
            match v {
                stream_delta::Delta::Text(v) => {
                    struct_ser.serialize_field("text", v)?;
                }
                stream_delta::Delta::Thinking(v) => {
                    struct_ser.serialize_field("thinking", v)?;
                }
                stream_delta::Delta::ToolStart(v) => {
                    struct_ser.serialize_field("toolStart", v)?;
                }
                stream_delta::Delta::ToolInput(v) => {
                    struct_ser.serialize_field("toolInput", v)?;
                }
            }
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for StreamDelta {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "message_id",
            "messageId",
            "text",
            "thinking",
            "tool_start",
            "toolStart",
            "tool_input",
            "toolInput",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            MessageId,
            Text,
            Thinking,
            ToolStart,
            ToolInput,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "messageId" | "message_id" => Ok(GeneratedField::MessageId),
                            "text" => Ok(GeneratedField::Text),
                            "thinking" => Ok(GeneratedField::Thinking),
                            "toolStart" | "tool_start" => Ok(GeneratedField::ToolStart),
                            "toolInput" | "tool_input" => Ok(GeneratedField::ToolInput),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = StreamDelta;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.StreamDelta")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<StreamDelta, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut message_id__ = None;
                let mut delta__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::MessageId => {
                            if message_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("messageId"));
                            }
                            message_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Text => {
                            if delta__.is_some() {
                                return Err(serde::de::Error::duplicate_field("text"));
                            }
                            delta__ = map_.next_value::<::std::option::Option<_>>()?.map(stream_delta::Delta::Text);
                        }
                        GeneratedField::Thinking => {
                            if delta__.is_some() {
                                return Err(serde::de::Error::duplicate_field("thinking"));
                            }
                            delta__ = map_.next_value::<::std::option::Option<_>>()?.map(stream_delta::Delta::Thinking);
                        }
                        GeneratedField::ToolStart => {
                            if delta__.is_some() {
                                return Err(serde::de::Error::duplicate_field("toolStart"));
                            }
                            delta__ = map_.next_value::<::std::option::Option<_>>()?.map(stream_delta::Delta::ToolStart)
;
                        }
                        GeneratedField::ToolInput => {
                            if delta__.is_some() {
                                return Err(serde::de::Error::duplicate_field("toolInput"));
                            }
                            delta__ = map_.next_value::<::std::option::Option<_>>()?.map(stream_delta::Delta::ToolInput)
;
                        }
                    }
                }
                Ok(StreamDelta {
                    message_id: message_id__.unwrap_or_default(),
                    delta: delta__,
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.StreamDelta", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for SubmitTurnRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.project_id.is_empty() {
            len += 1;
        }
        if !self.session_id.is_empty() {
            len += 1;
        }
        if self.user_input.is_some() {
            len += 1;
        }
        if self.target.is_some() {
            len += 1;
        }
        if self.workspace_override.is_some() {
            len += 1;
        }
        if !self.main_model_profile_id.is_empty() {
            len += 1;
        }
        if !self.evaluator_model_profile_id.is_empty() {
            len += 1;
        }
        if !self.lightweight_model_profile_id.is_empty() {
            len += 1;
        }
        if !self.skill_ids_override.is_empty() {
            len += 1;
        }
        if self.use_skill_ids_override {
            len += 1;
        }
        if !self.mcp_ids_override.is_empty() {
            len += 1;
        }
        if self.use_mcp_ids_override {
            len += 1;
        }
        if self.policy_override.is_some() {
            len += 1;
        }
        if !self.webhook_url.is_empty() {
            len += 1;
        }
        if self.inline_dispatch.is_some() {
            len += 1;
        }
        if self.compact_context {
            len += 1;
        }
        if self.lightweight_reasoning_effort.is_some() {
            len += 1;
        }
        if self.continue_run {
            len += 1;
        }
        if !self.policy_override_fields.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.SubmitTurnRequest", len)?;
        if !self.project_id.is_empty() {
            struct_ser.serialize_field("projectId", &self.project_id)?;
        }
        if !self.session_id.is_empty() {
            struct_ser.serialize_field("sessionId", &self.session_id)?;
        }
        if let Some(v) = self.user_input.as_ref() {
            struct_ser.serialize_field("userInput", v)?;
        }
        if let Some(v) = self.target.as_ref() {
            struct_ser.serialize_field("target", v)?;
        }
        if let Some(v) = self.workspace_override.as_ref() {
            struct_ser.serialize_field("workspaceOverride", v)?;
        }
        if !self.main_model_profile_id.is_empty() {
            struct_ser.serialize_field("mainModelProfileId", &self.main_model_profile_id)?;
        }
        if !self.evaluator_model_profile_id.is_empty() {
            struct_ser.serialize_field("evaluatorModelProfileId", &self.evaluator_model_profile_id)?;
        }
        if !self.lightweight_model_profile_id.is_empty() {
            struct_ser.serialize_field("lightweightModelProfileId", &self.lightweight_model_profile_id)?;
        }
        if !self.skill_ids_override.is_empty() {
            struct_ser.serialize_field("skillIdsOverride", &self.skill_ids_override)?;
        }
        if self.use_skill_ids_override {
            struct_ser.serialize_field("useSkillIdsOverride", &self.use_skill_ids_override)?;
        }
        if !self.mcp_ids_override.is_empty() {
            struct_ser.serialize_field("mcpIdsOverride", &self.mcp_ids_override)?;
        }
        if self.use_mcp_ids_override {
            struct_ser.serialize_field("useMcpIdsOverride", &self.use_mcp_ids_override)?;
        }
        if let Some(v) = self.policy_override.as_ref() {
            struct_ser.serialize_field("policyOverride", v)?;
        }
        if !self.webhook_url.is_empty() {
            struct_ser.serialize_field("webhookUrl", &self.webhook_url)?;
        }
        if let Some(v) = self.inline_dispatch.as_ref() {
            struct_ser.serialize_field("inlineDispatch", v)?;
        }
        if self.compact_context {
            struct_ser.serialize_field("compactContext", &self.compact_context)?;
        }
        if let Some(v) = self.lightweight_reasoning_effort.as_ref() {
            let v = ReasoningEffort::try_from(*v)
                .map_err(|_| serde::ser::Error::custom(format!("Invalid variant {}", *v)))?;
            struct_ser.serialize_field("lightweightReasoningEffort", &v)?;
        }
        if self.continue_run {
            struct_ser.serialize_field("continueRun", &self.continue_run)?;
        }
        if !self.policy_override_fields.is_empty() {
            struct_ser.serialize_field("policyOverrideFields", &self.policy_override_fields)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for SubmitTurnRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "project_id",
            "projectId",
            "session_id",
            "sessionId",
            "user_input",
            "userInput",
            "target",
            "workspace_override",
            "workspaceOverride",
            "main_model_profile_id",
            "mainModelProfileId",
            "evaluator_model_profile_id",
            "evaluatorModelProfileId",
            "lightweight_model_profile_id",
            "lightweightModelProfileId",
            "skill_ids_override",
            "skillIdsOverride",
            "use_skill_ids_override",
            "useSkillIdsOverride",
            "mcp_ids_override",
            "mcpIdsOverride",
            "use_mcp_ids_override",
            "useMcpIdsOverride",
            "policy_override",
            "policyOverride",
            "webhook_url",
            "webhookUrl",
            "inline_dispatch",
            "inlineDispatch",
            "compact_context",
            "compactContext",
            "lightweight_reasoning_effort",
            "lightweightReasoningEffort",
            "continue_run",
            "continueRun",
            "policy_override_fields",
            "policyOverrideFields",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            ProjectId,
            SessionId,
            UserInput,
            Target,
            WorkspaceOverride,
            MainModelProfileId,
            EvaluatorModelProfileId,
            LightweightModelProfileId,
            SkillIdsOverride,
            UseSkillIdsOverride,
            McpIdsOverride,
            UseMcpIdsOverride,
            PolicyOverride,
            WebhookUrl,
            InlineDispatch,
            CompactContext,
            LightweightReasoningEffort,
            ContinueRun,
            PolicyOverrideFields,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "projectId" | "project_id" => Ok(GeneratedField::ProjectId),
                            "sessionId" | "session_id" => Ok(GeneratedField::SessionId),
                            "userInput" | "user_input" => Ok(GeneratedField::UserInput),
                            "target" => Ok(GeneratedField::Target),
                            "workspaceOverride" | "workspace_override" => Ok(GeneratedField::WorkspaceOverride),
                            "mainModelProfileId" | "main_model_profile_id" => Ok(GeneratedField::MainModelProfileId),
                            "evaluatorModelProfileId" | "evaluator_model_profile_id" => Ok(GeneratedField::EvaluatorModelProfileId),
                            "lightweightModelProfileId" | "lightweight_model_profile_id" => Ok(GeneratedField::LightweightModelProfileId),
                            "skillIdsOverride" | "skill_ids_override" => Ok(GeneratedField::SkillIdsOverride),
                            "useSkillIdsOverride" | "use_skill_ids_override" => Ok(GeneratedField::UseSkillIdsOverride),
                            "mcpIdsOverride" | "mcp_ids_override" => Ok(GeneratedField::McpIdsOverride),
                            "useMcpIdsOverride" | "use_mcp_ids_override" => Ok(GeneratedField::UseMcpIdsOverride),
                            "policyOverride" | "policy_override" => Ok(GeneratedField::PolicyOverride),
                            "webhookUrl" | "webhook_url" => Ok(GeneratedField::WebhookUrl),
                            "inlineDispatch" | "inline_dispatch" => Ok(GeneratedField::InlineDispatch),
                            "compactContext" | "compact_context" => Ok(GeneratedField::CompactContext),
                            "lightweightReasoningEffort" | "lightweight_reasoning_effort" => Ok(GeneratedField::LightweightReasoningEffort),
                            "continueRun" | "continue_run" => Ok(GeneratedField::ContinueRun),
                            "policyOverrideFields" | "policy_override_fields" => Ok(GeneratedField::PolicyOverrideFields),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = SubmitTurnRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.SubmitTurnRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<SubmitTurnRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut project_id__ = None;
                let mut session_id__ = None;
                let mut user_input__ = None;
                let mut target__ = None;
                let mut workspace_override__ = None;
                let mut main_model_profile_id__ = None;
                let mut evaluator_model_profile_id__ = None;
                let mut lightweight_model_profile_id__ = None;
                let mut skill_ids_override__ = None;
                let mut use_skill_ids_override__ = None;
                let mut mcp_ids_override__ = None;
                let mut use_mcp_ids_override__ = None;
                let mut policy_override__ = None;
                let mut webhook_url__ = None;
                let mut inline_dispatch__ = None;
                let mut compact_context__ = None;
                let mut lightweight_reasoning_effort__ = None;
                let mut continue_run__ = None;
                let mut policy_override_fields__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::ProjectId => {
                            if project_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("projectId"));
                            }
                            project_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::SessionId => {
                            if session_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("sessionId"));
                            }
                            session_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::UserInput => {
                            if user_input__.is_some() {
                                return Err(serde::de::Error::duplicate_field("userInput"));
                            }
                            user_input__ = map_.next_value()?;
                        }
                        GeneratedField::Target => {
                            if target__.is_some() {
                                return Err(serde::de::Error::duplicate_field("target"));
                            }
                            target__ = map_.next_value()?;
                        }
                        GeneratedField::WorkspaceOverride => {
                            if workspace_override__.is_some() {
                                return Err(serde::de::Error::duplicate_field("workspaceOverride"));
                            }
                            workspace_override__ = map_.next_value()?;
                        }
                        GeneratedField::MainModelProfileId => {
                            if main_model_profile_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("mainModelProfileId"));
                            }
                            main_model_profile_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::EvaluatorModelProfileId => {
                            if evaluator_model_profile_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("evaluatorModelProfileId"));
                            }
                            evaluator_model_profile_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::LightweightModelProfileId => {
                            if lightweight_model_profile_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("lightweightModelProfileId"));
                            }
                            lightweight_model_profile_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::SkillIdsOverride => {
                            if skill_ids_override__.is_some() {
                                return Err(serde::de::Error::duplicate_field("skillIdsOverride"));
                            }
                            skill_ids_override__ = Some(map_.next_value()?);
                        }
                        GeneratedField::UseSkillIdsOverride => {
                            if use_skill_ids_override__.is_some() {
                                return Err(serde::de::Error::duplicate_field("useSkillIdsOverride"));
                            }
                            use_skill_ids_override__ = Some(map_.next_value()?);
                        }
                        GeneratedField::McpIdsOverride => {
                            if mcp_ids_override__.is_some() {
                                return Err(serde::de::Error::duplicate_field("mcpIdsOverride"));
                            }
                            mcp_ids_override__ = Some(map_.next_value()?);
                        }
                        GeneratedField::UseMcpIdsOverride => {
                            if use_mcp_ids_override__.is_some() {
                                return Err(serde::de::Error::duplicate_field("useMcpIdsOverride"));
                            }
                            use_mcp_ids_override__ = Some(map_.next_value()?);
                        }
                        GeneratedField::PolicyOverride => {
                            if policy_override__.is_some() {
                                return Err(serde::de::Error::duplicate_field("policyOverride"));
                            }
                            policy_override__ = map_.next_value()?;
                        }
                        GeneratedField::WebhookUrl => {
                            if webhook_url__.is_some() {
                                return Err(serde::de::Error::duplicate_field("webhookUrl"));
                            }
                            webhook_url__ = Some(map_.next_value()?);
                        }
                        GeneratedField::InlineDispatch => {
                            if inline_dispatch__.is_some() {
                                return Err(serde::de::Error::duplicate_field("inlineDispatch"));
                            }
                            inline_dispatch__ = map_.next_value()?;
                        }
                        GeneratedField::CompactContext => {
                            if compact_context__.is_some() {
                                return Err(serde::de::Error::duplicate_field("compactContext"));
                            }
                            compact_context__ = Some(map_.next_value()?);
                        }
                        GeneratedField::LightweightReasoningEffort => {
                            if lightweight_reasoning_effort__.is_some() {
                                return Err(serde::de::Error::duplicate_field("lightweightReasoningEffort"));
                            }
                            lightweight_reasoning_effort__ = map_.next_value::<::std::option::Option<ReasoningEffort>>()?.map(|x| x as i32);
                        }
                        GeneratedField::ContinueRun => {
                            if continue_run__.is_some() {
                                return Err(serde::de::Error::duplicate_field("continueRun"));
                            }
                            continue_run__ = Some(map_.next_value()?);
                        }
                        GeneratedField::PolicyOverrideFields => {
                            if policy_override_fields__.is_some() {
                                return Err(serde::de::Error::duplicate_field("policyOverrideFields"));
                            }
                            policy_override_fields__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(SubmitTurnRequest {
                    project_id: project_id__.unwrap_or_default(),
                    session_id: session_id__.unwrap_or_default(),
                    user_input: user_input__,
                    target: target__,
                    workspace_override: workspace_override__,
                    main_model_profile_id: main_model_profile_id__.unwrap_or_default(),
                    evaluator_model_profile_id: evaluator_model_profile_id__.unwrap_or_default(),
                    lightweight_model_profile_id: lightweight_model_profile_id__.unwrap_or_default(),
                    skill_ids_override: skill_ids_override__.unwrap_or_default(),
                    use_skill_ids_override: use_skill_ids_override__.unwrap_or_default(),
                    mcp_ids_override: mcp_ids_override__.unwrap_or_default(),
                    use_mcp_ids_override: use_mcp_ids_override__.unwrap_or_default(),
                    policy_override: policy_override__,
                    webhook_url: webhook_url__.unwrap_or_default(),
                    inline_dispatch: inline_dispatch__,
                    compact_context: compact_context__.unwrap_or_default(),
                    lightweight_reasoning_effort: lightweight_reasoning_effort__,
                    continue_run: continue_run__.unwrap_or_default(),
                    policy_override_fields: policy_override_fields__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.SubmitTurnRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for SubmitTurnResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.run_id.is_empty() {
            len += 1;
        }
        if !self.session_id.is_empty() {
            len += 1;
        }
        if self.status != 0 {
            len += 1;
        }
        if !self.api_version.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.SubmitTurnResponse", len)?;
        if !self.run_id.is_empty() {
            struct_ser.serialize_field("runId", &self.run_id)?;
        }
        if !self.session_id.is_empty() {
            struct_ser.serialize_field("sessionId", &self.session_id)?;
        }
        if self.status != 0 {
            let v = RunStatus::try_from(self.status)
                .map_err(|_| serde::ser::Error::custom(format!("Invalid variant {}", self.status)))?;
            struct_ser.serialize_field("status", &v)?;
        }
        if !self.api_version.is_empty() {
            struct_ser.serialize_field("apiVersion", &self.api_version)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for SubmitTurnResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "run_id",
            "runId",
            "session_id",
            "sessionId",
            "status",
            "api_version",
            "apiVersion",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            RunId,
            SessionId,
            Status,
            ApiVersion,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "runId" | "run_id" => Ok(GeneratedField::RunId),
                            "sessionId" | "session_id" => Ok(GeneratedField::SessionId),
                            "status" => Ok(GeneratedField::Status),
                            "apiVersion" | "api_version" => Ok(GeneratedField::ApiVersion),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = SubmitTurnResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.SubmitTurnResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<SubmitTurnResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut run_id__ = None;
                let mut session_id__ = None;
                let mut status__ = None;
                let mut api_version__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::RunId => {
                            if run_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("runId"));
                            }
                            run_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::SessionId => {
                            if session_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("sessionId"));
                            }
                            session_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Status => {
                            if status__.is_some() {
                                return Err(serde::de::Error::duplicate_field("status"));
                            }
                            status__ = Some(map_.next_value::<RunStatus>()? as i32);
                        }
                        GeneratedField::ApiVersion => {
                            if api_version__.is_some() {
                                return Err(serde::de::Error::duplicate_field("apiVersion"));
                            }
                            api_version__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(SubmitTurnResponse {
                    run_id: run_id__.unwrap_or_default(),
                    session_id: session_id__.unwrap_or_default(),
                    status: status__.unwrap_or_default(),
                    api_version: api_version__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.SubmitTurnResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for SubscribeRunEventsRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.run_id.is_empty() {
            len += 1;
        }
        if self.after_seq != 0 {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.SubscribeRunEventsRequest", len)?;
        if !self.run_id.is_empty() {
            struct_ser.serialize_field("runId", &self.run_id)?;
        }
        if self.after_seq != 0 {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("afterSeq", ToString::to_string(&self.after_seq).as_str())?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for SubscribeRunEventsRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "run_id",
            "runId",
            "after_seq",
            "afterSeq",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            RunId,
            AfterSeq,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "runId" | "run_id" => Ok(GeneratedField::RunId),
                            "afterSeq" | "after_seq" => Ok(GeneratedField::AfterSeq),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = SubscribeRunEventsRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.SubscribeRunEventsRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<SubscribeRunEventsRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut run_id__ = None;
                let mut after_seq__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::RunId => {
                            if run_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("runId"));
                            }
                            run_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::AfterSeq => {
                            if after_seq__.is_some() {
                                return Err(serde::de::Error::duplicate_field("afterSeq"));
                            }
                            after_seq__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                    }
                }
                Ok(SubscribeRunEventsRequest {
                    run_id: run_id__.unwrap_or_default(),
                    after_seq: after_seq__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.SubscribeRunEventsRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for TaskCommitBundle {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.run_id.is_empty() {
            len += 1;
        }
        if !self.session_id.is_empty() {
            len += 1;
        }
        if self.cancelled {
            len += 1;
        }
        if !self.error_message.is_empty() {
            len += 1;
        }
        if !self.final_messages.is_empty() {
            len += 1;
        }
        if !self.final_todos.is_empty() {
            len += 1;
        }
        if !self.memory_mutations.is_empty() {
            len += 1;
        }
        if self.git_outcome.is_some() {
            len += 1;
        }
        if !self.artifacts.is_empty() {
            len += 1;
        }
        if !self.usage_records.is_empty() {
            len += 1;
        }
        if !self.file_changes.is_empty() {
            len += 1;
        }
        if self.pause_reason != 0 {
            len += 1;
        }
        if !self.pause_detail.is_empty() {
            len += 1;
        }
        if !self.goal_unverified_reason.is_empty() {
            len += 1;
        }
        if self.replace_todos {
            len += 1;
        }
        if self.commit_version != 0 {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.TaskCommitBundle", len)?;
        if !self.run_id.is_empty() {
            struct_ser.serialize_field("runId", &self.run_id)?;
        }
        if !self.session_id.is_empty() {
            struct_ser.serialize_field("sessionId", &self.session_id)?;
        }
        if self.cancelled {
            struct_ser.serialize_field("cancelled", &self.cancelled)?;
        }
        if !self.error_message.is_empty() {
            struct_ser.serialize_field("errorMessage", &self.error_message)?;
        }
        if !self.final_messages.is_empty() {
            struct_ser.serialize_field("finalMessages", &self.final_messages)?;
        }
        if !self.final_todos.is_empty() {
            struct_ser.serialize_field("finalTodos", &self.final_todos)?;
        }
        if !self.memory_mutations.is_empty() {
            struct_ser.serialize_field("memoryMutations", &self.memory_mutations)?;
        }
        if let Some(v) = self.git_outcome.as_ref() {
            struct_ser.serialize_field("gitOutcome", v)?;
        }
        if !self.artifacts.is_empty() {
            struct_ser.serialize_field("artifacts", &self.artifacts)?;
        }
        if !self.usage_records.is_empty() {
            struct_ser.serialize_field("usageRecords", &self.usage_records)?;
        }
        if !self.file_changes.is_empty() {
            struct_ser.serialize_field("fileChanges", &self.file_changes)?;
        }
        if self.pause_reason != 0 {
            let v = PauseReason::try_from(self.pause_reason)
                .map_err(|_| serde::ser::Error::custom(format!("Invalid variant {}", self.pause_reason)))?;
            struct_ser.serialize_field("pauseReason", &v)?;
        }
        if !self.pause_detail.is_empty() {
            struct_ser.serialize_field("pauseDetail", &self.pause_detail)?;
        }
        if !self.goal_unverified_reason.is_empty() {
            struct_ser.serialize_field("goalUnverifiedReason", &self.goal_unverified_reason)?;
        }
        if self.replace_todos {
            struct_ser.serialize_field("replaceTodos", &self.replace_todos)?;
        }
        if self.commit_version != 0 {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("commitVersion", ToString::to_string(&self.commit_version).as_str())?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for TaskCommitBundle {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "run_id",
            "runId",
            "session_id",
            "sessionId",
            "cancelled",
            "error_message",
            "errorMessage",
            "final_messages",
            "finalMessages",
            "final_todos",
            "finalTodos",
            "memory_mutations",
            "memoryMutations",
            "git_outcome",
            "gitOutcome",
            "artifacts",
            "usage_records",
            "usageRecords",
            "file_changes",
            "fileChanges",
            "pause_reason",
            "pauseReason",
            "pause_detail",
            "pauseDetail",
            "goal_unverified_reason",
            "goalUnverifiedReason",
            "replace_todos",
            "replaceTodos",
            "commit_version",
            "commitVersion",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            RunId,
            SessionId,
            Cancelled,
            ErrorMessage,
            FinalMessages,
            FinalTodos,
            MemoryMutations,
            GitOutcome,
            Artifacts,
            UsageRecords,
            FileChanges,
            PauseReason,
            PauseDetail,
            GoalUnverifiedReason,
            ReplaceTodos,
            CommitVersion,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "runId" | "run_id" => Ok(GeneratedField::RunId),
                            "sessionId" | "session_id" => Ok(GeneratedField::SessionId),
                            "cancelled" => Ok(GeneratedField::Cancelled),
                            "errorMessage" | "error_message" => Ok(GeneratedField::ErrorMessage),
                            "finalMessages" | "final_messages" => Ok(GeneratedField::FinalMessages),
                            "finalTodos" | "final_todos" => Ok(GeneratedField::FinalTodos),
                            "memoryMutations" | "memory_mutations" => Ok(GeneratedField::MemoryMutations),
                            "gitOutcome" | "git_outcome" => Ok(GeneratedField::GitOutcome),
                            "artifacts" => Ok(GeneratedField::Artifacts),
                            "usageRecords" | "usage_records" => Ok(GeneratedField::UsageRecords),
                            "fileChanges" | "file_changes" => Ok(GeneratedField::FileChanges),
                            "pauseReason" | "pause_reason" => Ok(GeneratedField::PauseReason),
                            "pauseDetail" | "pause_detail" => Ok(GeneratedField::PauseDetail),
                            "goalUnverifiedReason" | "goal_unverified_reason" => Ok(GeneratedField::GoalUnverifiedReason),
                            "replaceTodos" | "replace_todos" => Ok(GeneratedField::ReplaceTodos),
                            "commitVersion" | "commit_version" => Ok(GeneratedField::CommitVersion),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = TaskCommitBundle;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.TaskCommitBundle")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<TaskCommitBundle, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut run_id__ = None;
                let mut session_id__ = None;
                let mut cancelled__ = None;
                let mut error_message__ = None;
                let mut final_messages__ = None;
                let mut final_todos__ = None;
                let mut memory_mutations__ = None;
                let mut git_outcome__ = None;
                let mut artifacts__ = None;
                let mut usage_records__ = None;
                let mut file_changes__ = None;
                let mut pause_reason__ = None;
                let mut pause_detail__ = None;
                let mut goal_unverified_reason__ = None;
                let mut replace_todos__ = None;
                let mut commit_version__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::RunId => {
                            if run_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("runId"));
                            }
                            run_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::SessionId => {
                            if session_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("sessionId"));
                            }
                            session_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Cancelled => {
                            if cancelled__.is_some() {
                                return Err(serde::de::Error::duplicate_field("cancelled"));
                            }
                            cancelled__ = Some(map_.next_value()?);
                        }
                        GeneratedField::ErrorMessage => {
                            if error_message__.is_some() {
                                return Err(serde::de::Error::duplicate_field("errorMessage"));
                            }
                            error_message__ = Some(map_.next_value()?);
                        }
                        GeneratedField::FinalMessages => {
                            if final_messages__.is_some() {
                                return Err(serde::de::Error::duplicate_field("finalMessages"));
                            }
                            final_messages__ = Some(map_.next_value()?);
                        }
                        GeneratedField::FinalTodos => {
                            if final_todos__.is_some() {
                                return Err(serde::de::Error::duplicate_field("finalTodos"));
                            }
                            final_todos__ = Some(map_.next_value()?);
                        }
                        GeneratedField::MemoryMutations => {
                            if memory_mutations__.is_some() {
                                return Err(serde::de::Error::duplicate_field("memoryMutations"));
                            }
                            memory_mutations__ = Some(map_.next_value()?);
                        }
                        GeneratedField::GitOutcome => {
                            if git_outcome__.is_some() {
                                return Err(serde::de::Error::duplicate_field("gitOutcome"));
                            }
                            git_outcome__ = map_.next_value()?;
                        }
                        GeneratedField::Artifacts => {
                            if artifacts__.is_some() {
                                return Err(serde::de::Error::duplicate_field("artifacts"));
                            }
                            artifacts__ = Some(map_.next_value()?);
                        }
                        GeneratedField::UsageRecords => {
                            if usage_records__.is_some() {
                                return Err(serde::de::Error::duplicate_field("usageRecords"));
                            }
                            usage_records__ = Some(map_.next_value()?);
                        }
                        GeneratedField::FileChanges => {
                            if file_changes__.is_some() {
                                return Err(serde::de::Error::duplicate_field("fileChanges"));
                            }
                            file_changes__ = Some(map_.next_value()?);
                        }
                        GeneratedField::PauseReason => {
                            if pause_reason__.is_some() {
                                return Err(serde::de::Error::duplicate_field("pauseReason"));
                            }
                            pause_reason__ = Some(map_.next_value::<PauseReason>()? as i32);
                        }
                        GeneratedField::PauseDetail => {
                            if pause_detail__.is_some() {
                                return Err(serde::de::Error::duplicate_field("pauseDetail"));
                            }
                            pause_detail__ = Some(map_.next_value()?);
                        }
                        GeneratedField::GoalUnverifiedReason => {
                            if goal_unverified_reason__.is_some() {
                                return Err(serde::de::Error::duplicate_field("goalUnverifiedReason"));
                            }
                            goal_unverified_reason__ = Some(map_.next_value()?);
                        }
                        GeneratedField::ReplaceTodos => {
                            if replace_todos__.is_some() {
                                return Err(serde::de::Error::duplicate_field("replaceTodos"));
                            }
                            replace_todos__ = Some(map_.next_value()?);
                        }
                        GeneratedField::CommitVersion => {
                            if commit_version__.is_some() {
                                return Err(serde::de::Error::duplicate_field("commitVersion"));
                            }
                            commit_version__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                    }
                }
                Ok(TaskCommitBundle {
                    run_id: run_id__.unwrap_or_default(),
                    session_id: session_id__.unwrap_or_default(),
                    cancelled: cancelled__.unwrap_or_default(),
                    error_message: error_message__.unwrap_or_default(),
                    final_messages: final_messages__.unwrap_or_default(),
                    final_todos: final_todos__.unwrap_or_default(),
                    memory_mutations: memory_mutations__.unwrap_or_default(),
                    git_outcome: git_outcome__,
                    artifacts: artifacts__.unwrap_or_default(),
                    usage_records: usage_records__.unwrap_or_default(),
                    file_changes: file_changes__.unwrap_or_default(),
                    pause_reason: pause_reason__.unwrap_or_default(),
                    pause_detail: pause_detail__.unwrap_or_default(),
                    goal_unverified_reason: goal_unverified_reason__.unwrap_or_default(),
                    replace_todos: replace_todos__.unwrap_or_default(),
                    commit_version: commit_version__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.TaskCommitBundle", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for TaskDispatchBundle {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.tenant_id.is_empty() {
            len += 1;
        }
        if !self.project_id.is_empty() {
            len += 1;
        }
        if !self.session_id.is_empty() {
            len += 1;
        }
        if !self.run_id.is_empty() {
            len += 1;
        }
        if self.target.is_some() {
            len += 1;
        }
        if self.workspace.is_some() {
            len += 1;
        }
        if !self.history_messages.is_empty() {
            len += 1;
        }
        if !self.todos.is_empty() {
            len += 1;
        }
        if self.user_input.is_some() {
            len += 1;
        }
        if !self.memories.is_empty() {
            len += 1;
        }
        if !self.skills.is_empty() {
            len += 1;
        }
        if !self.mcp_servers.is_empty() {
            len += 1;
        }
        if !self.acp_agents.is_empty() {
            len += 1;
        }
        if self.models.is_some() {
            len += 1;
        }
        if self.policy.is_some() {
            len += 1;
        }
        if !self.artifact_upload_base_url.is_empty() {
            len += 1;
        }
        if !self.artifact_upload_token.is_empty() {
            len += 1;
        }
        if self.compact_context {
            len += 1;
        }
        if !self.github_access_token.is_empty() {
            len += 1;
        }
        if self.github_token_expires_at_unix_ms != 0 {
            len += 1;
        }
        if !self.github_bot_name.is_empty() {
            len += 1;
        }
        if !self.github_bot_email.is_empty() {
            len += 1;
        }
        if self.continue_run {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.TaskDispatchBundle", len)?;
        if !self.tenant_id.is_empty() {
            struct_ser.serialize_field("tenantId", &self.tenant_id)?;
        }
        if !self.project_id.is_empty() {
            struct_ser.serialize_field("projectId", &self.project_id)?;
        }
        if !self.session_id.is_empty() {
            struct_ser.serialize_field("sessionId", &self.session_id)?;
        }
        if !self.run_id.is_empty() {
            struct_ser.serialize_field("runId", &self.run_id)?;
        }
        if let Some(v) = self.target.as_ref() {
            struct_ser.serialize_field("target", v)?;
        }
        if let Some(v) = self.workspace.as_ref() {
            struct_ser.serialize_field("workspace", v)?;
        }
        if !self.history_messages.is_empty() {
            struct_ser.serialize_field("historyMessages", &self.history_messages)?;
        }
        if !self.todos.is_empty() {
            struct_ser.serialize_field("todos", &self.todos)?;
        }
        if let Some(v) = self.user_input.as_ref() {
            struct_ser.serialize_field("userInput", v)?;
        }
        if !self.memories.is_empty() {
            struct_ser.serialize_field("memories", &self.memories)?;
        }
        if !self.skills.is_empty() {
            struct_ser.serialize_field("skills", &self.skills)?;
        }
        if !self.mcp_servers.is_empty() {
            struct_ser.serialize_field("mcpServers", &self.mcp_servers)?;
        }
        if !self.acp_agents.is_empty() {
            struct_ser.serialize_field("acpAgents", &self.acp_agents)?;
        }
        if let Some(v) = self.models.as_ref() {
            struct_ser.serialize_field("models", v)?;
        }
        if let Some(v) = self.policy.as_ref() {
            struct_ser.serialize_field("policy", v)?;
        }
        if !self.artifact_upload_base_url.is_empty() {
            struct_ser.serialize_field("artifactUploadBaseUrl", &self.artifact_upload_base_url)?;
        }
        if !self.artifact_upload_token.is_empty() {
            struct_ser.serialize_field("artifactUploadToken", &self.artifact_upload_token)?;
        }
        if self.compact_context {
            struct_ser.serialize_field("compactContext", &self.compact_context)?;
        }
        if !self.github_access_token.is_empty() {
            struct_ser.serialize_field("githubAccessToken", &self.github_access_token)?;
        }
        if self.github_token_expires_at_unix_ms != 0 {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("githubTokenExpiresAtUnixMs", ToString::to_string(&self.github_token_expires_at_unix_ms).as_str())?;
        }
        if !self.github_bot_name.is_empty() {
            struct_ser.serialize_field("githubBotName", &self.github_bot_name)?;
        }
        if !self.github_bot_email.is_empty() {
            struct_ser.serialize_field("githubBotEmail", &self.github_bot_email)?;
        }
        if self.continue_run {
            struct_ser.serialize_field("continueRun", &self.continue_run)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for TaskDispatchBundle {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "tenant_id",
            "tenantId",
            "project_id",
            "projectId",
            "session_id",
            "sessionId",
            "run_id",
            "runId",
            "target",
            "workspace",
            "history_messages",
            "historyMessages",
            "todos",
            "user_input",
            "userInput",
            "memories",
            "skills",
            "mcp_servers",
            "mcpServers",
            "acp_agents",
            "acpAgents",
            "models",
            "policy",
            "artifact_upload_base_url",
            "artifactUploadBaseUrl",
            "artifact_upload_token",
            "artifactUploadToken",
            "compact_context",
            "compactContext",
            "github_access_token",
            "githubAccessToken",
            "github_token_expires_at_unix_ms",
            "githubTokenExpiresAtUnixMs",
            "github_bot_name",
            "githubBotName",
            "github_bot_email",
            "githubBotEmail",
            "continue_run",
            "continueRun",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            TenantId,
            ProjectId,
            SessionId,
            RunId,
            Target,
            Workspace,
            HistoryMessages,
            Todos,
            UserInput,
            Memories,
            Skills,
            McpServers,
            AcpAgents,
            Models,
            Policy,
            ArtifactUploadBaseUrl,
            ArtifactUploadToken,
            CompactContext,
            GithubAccessToken,
            GithubTokenExpiresAtUnixMs,
            GithubBotName,
            GithubBotEmail,
            ContinueRun,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "tenantId" | "tenant_id" => Ok(GeneratedField::TenantId),
                            "projectId" | "project_id" => Ok(GeneratedField::ProjectId),
                            "sessionId" | "session_id" => Ok(GeneratedField::SessionId),
                            "runId" | "run_id" => Ok(GeneratedField::RunId),
                            "target" => Ok(GeneratedField::Target),
                            "workspace" => Ok(GeneratedField::Workspace),
                            "historyMessages" | "history_messages" => Ok(GeneratedField::HistoryMessages),
                            "todos" => Ok(GeneratedField::Todos),
                            "userInput" | "user_input" => Ok(GeneratedField::UserInput),
                            "memories" => Ok(GeneratedField::Memories),
                            "skills" => Ok(GeneratedField::Skills),
                            "mcpServers" | "mcp_servers" => Ok(GeneratedField::McpServers),
                            "acpAgents" | "acp_agents" => Ok(GeneratedField::AcpAgents),
                            "models" => Ok(GeneratedField::Models),
                            "policy" => Ok(GeneratedField::Policy),
                            "artifactUploadBaseUrl" | "artifact_upload_base_url" => Ok(GeneratedField::ArtifactUploadBaseUrl),
                            "artifactUploadToken" | "artifact_upload_token" => Ok(GeneratedField::ArtifactUploadToken),
                            "compactContext" | "compact_context" => Ok(GeneratedField::CompactContext),
                            "githubAccessToken" | "github_access_token" => Ok(GeneratedField::GithubAccessToken),
                            "githubTokenExpiresAtUnixMs" | "github_token_expires_at_unix_ms" => Ok(GeneratedField::GithubTokenExpiresAtUnixMs),
                            "githubBotName" | "github_bot_name" => Ok(GeneratedField::GithubBotName),
                            "githubBotEmail" | "github_bot_email" => Ok(GeneratedField::GithubBotEmail),
                            "continueRun" | "continue_run" => Ok(GeneratedField::ContinueRun),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = TaskDispatchBundle;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.TaskDispatchBundle")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<TaskDispatchBundle, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut tenant_id__ = None;
                let mut project_id__ = None;
                let mut session_id__ = None;
                let mut run_id__ = None;
                let mut target__ = None;
                let mut workspace__ = None;
                let mut history_messages__ = None;
                let mut todos__ = None;
                let mut user_input__ = None;
                let mut memories__ = None;
                let mut skills__ = None;
                let mut mcp_servers__ = None;
                let mut acp_agents__ = None;
                let mut models__ = None;
                let mut policy__ = None;
                let mut artifact_upload_base_url__ = None;
                let mut artifact_upload_token__ = None;
                let mut compact_context__ = None;
                let mut github_access_token__ = None;
                let mut github_token_expires_at_unix_ms__ = None;
                let mut github_bot_name__ = None;
                let mut github_bot_email__ = None;
                let mut continue_run__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::TenantId => {
                            if tenant_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("tenantId"));
                            }
                            tenant_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::ProjectId => {
                            if project_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("projectId"));
                            }
                            project_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::SessionId => {
                            if session_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("sessionId"));
                            }
                            session_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::RunId => {
                            if run_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("runId"));
                            }
                            run_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Target => {
                            if target__.is_some() {
                                return Err(serde::de::Error::duplicate_field("target"));
                            }
                            target__ = map_.next_value()?;
                        }
                        GeneratedField::Workspace => {
                            if workspace__.is_some() {
                                return Err(serde::de::Error::duplicate_field("workspace"));
                            }
                            workspace__ = map_.next_value()?;
                        }
                        GeneratedField::HistoryMessages => {
                            if history_messages__.is_some() {
                                return Err(serde::de::Error::duplicate_field("historyMessages"));
                            }
                            history_messages__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Todos => {
                            if todos__.is_some() {
                                return Err(serde::de::Error::duplicate_field("todos"));
                            }
                            todos__ = Some(map_.next_value()?);
                        }
                        GeneratedField::UserInput => {
                            if user_input__.is_some() {
                                return Err(serde::de::Error::duplicate_field("userInput"));
                            }
                            user_input__ = map_.next_value()?;
                        }
                        GeneratedField::Memories => {
                            if memories__.is_some() {
                                return Err(serde::de::Error::duplicate_field("memories"));
                            }
                            memories__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Skills => {
                            if skills__.is_some() {
                                return Err(serde::de::Error::duplicate_field("skills"));
                            }
                            skills__ = Some(map_.next_value()?);
                        }
                        GeneratedField::McpServers => {
                            if mcp_servers__.is_some() {
                                return Err(serde::de::Error::duplicate_field("mcpServers"));
                            }
                            mcp_servers__ = Some(map_.next_value()?);
                        }
                        GeneratedField::AcpAgents => {
                            if acp_agents__.is_some() {
                                return Err(serde::de::Error::duplicate_field("acpAgents"));
                            }
                            acp_agents__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Models => {
                            if models__.is_some() {
                                return Err(serde::de::Error::duplicate_field("models"));
                            }
                            models__ = map_.next_value()?;
                        }
                        GeneratedField::Policy => {
                            if policy__.is_some() {
                                return Err(serde::de::Error::duplicate_field("policy"));
                            }
                            policy__ = map_.next_value()?;
                        }
                        GeneratedField::ArtifactUploadBaseUrl => {
                            if artifact_upload_base_url__.is_some() {
                                return Err(serde::de::Error::duplicate_field("artifactUploadBaseUrl"));
                            }
                            artifact_upload_base_url__ = Some(map_.next_value()?);
                        }
                        GeneratedField::ArtifactUploadToken => {
                            if artifact_upload_token__.is_some() {
                                return Err(serde::de::Error::duplicate_field("artifactUploadToken"));
                            }
                            artifact_upload_token__ = Some(map_.next_value()?);
                        }
                        GeneratedField::CompactContext => {
                            if compact_context__.is_some() {
                                return Err(serde::de::Error::duplicate_field("compactContext"));
                            }
                            compact_context__ = Some(map_.next_value()?);
                        }
                        GeneratedField::GithubAccessToken => {
                            if github_access_token__.is_some() {
                                return Err(serde::de::Error::duplicate_field("githubAccessToken"));
                            }
                            github_access_token__ = Some(map_.next_value()?);
                        }
                        GeneratedField::GithubTokenExpiresAtUnixMs => {
                            if github_token_expires_at_unix_ms__.is_some() {
                                return Err(serde::de::Error::duplicate_field("githubTokenExpiresAtUnixMs"));
                            }
                            github_token_expires_at_unix_ms__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::GithubBotName => {
                            if github_bot_name__.is_some() {
                                return Err(serde::de::Error::duplicate_field("githubBotName"));
                            }
                            github_bot_name__ = Some(map_.next_value()?);
                        }
                        GeneratedField::GithubBotEmail => {
                            if github_bot_email__.is_some() {
                                return Err(serde::de::Error::duplicate_field("githubBotEmail"));
                            }
                            github_bot_email__ = Some(map_.next_value()?);
                        }
                        GeneratedField::ContinueRun => {
                            if continue_run__.is_some() {
                                return Err(serde::de::Error::duplicate_field("continueRun"));
                            }
                            continue_run__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(TaskDispatchBundle {
                    tenant_id: tenant_id__.unwrap_or_default(),
                    project_id: project_id__.unwrap_or_default(),
                    session_id: session_id__.unwrap_or_default(),
                    run_id: run_id__.unwrap_or_default(),
                    target: target__,
                    workspace: workspace__,
                    history_messages: history_messages__.unwrap_or_default(),
                    todos: todos__.unwrap_or_default(),
                    user_input: user_input__,
                    memories: memories__.unwrap_or_default(),
                    skills: skills__.unwrap_or_default(),
                    mcp_servers: mcp_servers__.unwrap_or_default(),
                    acp_agents: acp_agents__.unwrap_or_default(),
                    models: models__,
                    policy: policy__,
                    artifact_upload_base_url: artifact_upload_base_url__.unwrap_or_default(),
                    artifact_upload_token: artifact_upload_token__.unwrap_or_default(),
                    compact_context: compact_context__.unwrap_or_default(),
                    github_access_token: github_access_token__.unwrap_or_default(),
                    github_token_expires_at_unix_ms: github_token_expires_at_unix_ms__.unwrap_or_default(),
                    github_bot_name: github_bot_name__.unwrap_or_default(),
                    github_bot_email: github_bot_email__.unwrap_or_default(),
                    continue_run: continue_run__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.TaskDispatchBundle", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for TestGitHubAppConnectionRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let len = 0;
        let struct_ser = serializer.serialize_struct("harness.v1.TestGitHubAppConnectionRequest", len)?;
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for TestGitHubAppConnectionRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                            Err(serde::de::Error::unknown_field(value, FIELDS))
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = TestGitHubAppConnectionRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.TestGitHubAppConnectionRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<TestGitHubAppConnectionRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                while map_.next_key::<GeneratedField>()?.is_some() {
                    let _ = map_.next_value::<serde::de::IgnoredAny>()?;
                }
                Ok(TestGitHubAppConnectionRequest {
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.TestGitHubAppConnectionRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for TestGitHubAppConnectionResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.status.is_some() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.TestGitHubAppConnectionResponse", len)?;
        if let Some(v) = self.status.as_ref() {
            struct_ser.serialize_field("status", v)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for TestGitHubAppConnectionResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "status",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Status,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "status" => Ok(GeneratedField::Status),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = TestGitHubAppConnectionResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.TestGitHubAppConnectionResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<TestGitHubAppConnectionResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut status__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Status => {
                            if status__.is_some() {
                                return Err(serde::de::Error::duplicate_field("status"));
                            }
                            status__ = map_.next_value()?;
                        }
                    }
                }
                Ok(TestGitHubAppConnectionResponse {
                    status: status__,
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.TestGitHubAppConnectionResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for TodoItem {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.id.is_empty() {
            len += 1;
        }
        if !self.content.is_empty() {
            len += 1;
        }
        if self.status != 0 {
            len += 1;
        }
        if !self.active_form.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.TodoItem", len)?;
        if !self.id.is_empty() {
            struct_ser.serialize_field("id", &self.id)?;
        }
        if !self.content.is_empty() {
            struct_ser.serialize_field("content", &self.content)?;
        }
        if self.status != 0 {
            let v = TodoStatus::try_from(self.status)
                .map_err(|_| serde::ser::Error::custom(format!("Invalid variant {}", self.status)))?;
            struct_ser.serialize_field("status", &v)?;
        }
        if !self.active_form.is_empty() {
            struct_ser.serialize_field("activeForm", &self.active_form)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for TodoItem {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "id",
            "content",
            "status",
            "active_form",
            "activeForm",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Id,
            Content,
            Status,
            ActiveForm,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "id" => Ok(GeneratedField::Id),
                            "content" => Ok(GeneratedField::Content),
                            "status" => Ok(GeneratedField::Status),
                            "activeForm" | "active_form" => Ok(GeneratedField::ActiveForm),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = TodoItem;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.TodoItem")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<TodoItem, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut id__ = None;
                let mut content__ = None;
                let mut status__ = None;
                let mut active_form__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Id => {
                            if id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("id"));
                            }
                            id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Content => {
                            if content__.is_some() {
                                return Err(serde::de::Error::duplicate_field("content"));
                            }
                            content__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Status => {
                            if status__.is_some() {
                                return Err(serde::de::Error::duplicate_field("status"));
                            }
                            status__ = Some(map_.next_value::<TodoStatus>()? as i32);
                        }
                        GeneratedField::ActiveForm => {
                            if active_form__.is_some() {
                                return Err(serde::de::Error::duplicate_field("activeForm"));
                            }
                            active_form__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(TodoItem {
                    id: id__.unwrap_or_default(),
                    content: content__.unwrap_or_default(),
                    status: status__.unwrap_or_default(),
                    active_form: active_form__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.TodoItem", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for TodoStatus {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let variant = match self {
            Self::Unspecified => "TODO_STATUS_UNSPECIFIED",
            Self::Pending => "TODO_STATUS_PENDING",
            Self::InProgress => "TODO_STATUS_IN_PROGRESS",
            Self::Completed => "TODO_STATUS_COMPLETED",
        };
        serializer.serialize_str(variant)
    }
}
impl<'de> serde::Deserialize<'de> for TodoStatus {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "TODO_STATUS_UNSPECIFIED",
            "TODO_STATUS_PENDING",
            "TODO_STATUS_IN_PROGRESS",
            "TODO_STATUS_COMPLETED",
        ];

        struct GeneratedVisitor;

        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = TodoStatus;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(formatter, "expected one of: {:?}", &FIELDS)
            }

            fn visit_i64<E>(self, v: i64) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                i32::try_from(v)
                    .ok()
                    .and_then(|x| x.try_into().ok())
                    .ok_or_else(|| {
                        serde::de::Error::invalid_value(serde::de::Unexpected::Signed(v), &self)
                    })
            }

            fn visit_u64<E>(self, v: u64) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                i32::try_from(v)
                    .ok()
                    .and_then(|x| x.try_into().ok())
                    .ok_or_else(|| {
                        serde::de::Error::invalid_value(serde::de::Unexpected::Unsigned(v), &self)
                    })
            }

            fn visit_str<E>(self, value: &str) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                match value {
                    "TODO_STATUS_UNSPECIFIED" => Ok(TodoStatus::Unspecified),
                    "TODO_STATUS_PENDING" => Ok(TodoStatus::Pending),
                    "TODO_STATUS_IN_PROGRESS" => Ok(TodoStatus::InProgress),
                    "TODO_STATUS_COMPLETED" => Ok(TodoStatus::Completed),
                    _ => Err(serde::de::Error::unknown_variant(value, FIELDS)),
                }
            }
        }
        deserializer.deserialize_any(GeneratedVisitor)
    }
}
impl serde::Serialize for TodosUpdated {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.todos.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.TodosUpdated", len)?;
        if !self.todos.is_empty() {
            struct_ser.serialize_field("todos", &self.todos)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for TodosUpdated {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "todos",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Todos,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "todos" => Ok(GeneratedField::Todos),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = TodosUpdated;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.TodosUpdated")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<TodosUpdated, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut todos__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Todos => {
                            if todos__.is_some() {
                                return Err(serde::de::Error::duplicate_field("todos"));
                            }
                            todos__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(TodosUpdated {
                    todos: todos__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.TodosUpdated", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for TokenUsage {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.input_tokens != 0 {
            len += 1;
        }
        if self.output_tokens != 0 {
            len += 1;
        }
        if self.cache_read_tokens != 0 {
            len += 1;
        }
        if self.cache_write_tokens != 0 {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.TokenUsage", len)?;
        if self.input_tokens != 0 {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("inputTokens", ToString::to_string(&self.input_tokens).as_str())?;
        }
        if self.output_tokens != 0 {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("outputTokens", ToString::to_string(&self.output_tokens).as_str())?;
        }
        if self.cache_read_tokens != 0 {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("cacheReadTokens", ToString::to_string(&self.cache_read_tokens).as_str())?;
        }
        if self.cache_write_tokens != 0 {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("cacheWriteTokens", ToString::to_string(&self.cache_write_tokens).as_str())?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for TokenUsage {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "input_tokens",
            "inputTokens",
            "output_tokens",
            "outputTokens",
            "cache_read_tokens",
            "cacheReadTokens",
            "cache_write_tokens",
            "cacheWriteTokens",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            InputTokens,
            OutputTokens,
            CacheReadTokens,
            CacheWriteTokens,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "inputTokens" | "input_tokens" => Ok(GeneratedField::InputTokens),
                            "outputTokens" | "output_tokens" => Ok(GeneratedField::OutputTokens),
                            "cacheReadTokens" | "cache_read_tokens" => Ok(GeneratedField::CacheReadTokens),
                            "cacheWriteTokens" | "cache_write_tokens" => Ok(GeneratedField::CacheWriteTokens),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = TokenUsage;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.TokenUsage")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<TokenUsage, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut input_tokens__ = None;
                let mut output_tokens__ = None;
                let mut cache_read_tokens__ = None;
                let mut cache_write_tokens__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::InputTokens => {
                            if input_tokens__.is_some() {
                                return Err(serde::de::Error::duplicate_field("inputTokens"));
                            }
                            input_tokens__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::OutputTokens => {
                            if output_tokens__.is_some() {
                                return Err(serde::de::Error::duplicate_field("outputTokens"));
                            }
                            output_tokens__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::CacheReadTokens => {
                            if cache_read_tokens__.is_some() {
                                return Err(serde::de::Error::duplicate_field("cacheReadTokens"));
                            }
                            cache_read_tokens__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::CacheWriteTokens => {
                            if cache_write_tokens__.is_some() {
                                return Err(serde::de::Error::duplicate_field("cacheWriteTokens"));
                            }
                            cache_write_tokens__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                    }
                }
                Ok(TokenUsage {
                    input_tokens: input_tokens__.unwrap_or_default(),
                    output_tokens: output_tokens__.unwrap_or_default(),
                    cache_read_tokens: cache_read_tokens__.unwrap_or_default(),
                    cache_write_tokens: cache_write_tokens__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.TokenUsage", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ToolInputDelta {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.tool_use_id.is_empty() {
            len += 1;
        }
        if !self.partial_json.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.ToolInputDelta", len)?;
        if !self.tool_use_id.is_empty() {
            struct_ser.serialize_field("toolUseId", &self.tool_use_id)?;
        }
        if !self.partial_json.is_empty() {
            struct_ser.serialize_field("partialJson", &self.partial_json)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ToolInputDelta {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "tool_use_id",
            "toolUseId",
            "partial_json",
            "partialJson",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            ToolUseId,
            PartialJson,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "toolUseId" | "tool_use_id" => Ok(GeneratedField::ToolUseId),
                            "partialJson" | "partial_json" => Ok(GeneratedField::PartialJson),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ToolInputDelta;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ToolInputDelta")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ToolInputDelta, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut tool_use_id__ = None;
                let mut partial_json__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::ToolUseId => {
                            if tool_use_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("toolUseId"));
                            }
                            tool_use_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::PartialJson => {
                            if partial_json__.is_some() {
                                return Err(serde::de::Error::duplicate_field("partialJson"));
                            }
                            partial_json__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(ToolInputDelta {
                    tool_use_id: tool_use_id__.unwrap_or_default(),
                    partial_json: partial_json__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ToolInputDelta", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ToolResult {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.tool_use_id.is_empty() {
            len += 1;
        }
        if !self.content.is_empty() {
            len += 1;
        }
        if self.is_error {
            len += 1;
        }
        if !self.images.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.ToolResult", len)?;
        if !self.tool_use_id.is_empty() {
            struct_ser.serialize_field("toolUseId", &self.tool_use_id)?;
        }
        if !self.content.is_empty() {
            struct_ser.serialize_field("content", &self.content)?;
        }
        if self.is_error {
            struct_ser.serialize_field("isError", &self.is_error)?;
        }
        if !self.images.is_empty() {
            struct_ser.serialize_field("images", &self.images)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ToolResult {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "tool_use_id",
            "toolUseId",
            "content",
            "is_error",
            "isError",
            "images",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            ToolUseId,
            Content,
            IsError,
            Images,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "toolUseId" | "tool_use_id" => Ok(GeneratedField::ToolUseId),
                            "content" => Ok(GeneratedField::Content),
                            "isError" | "is_error" => Ok(GeneratedField::IsError),
                            "images" => Ok(GeneratedField::Images),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ToolResult;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ToolResult")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ToolResult, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut tool_use_id__ = None;
                let mut content__ = None;
                let mut is_error__ = None;
                let mut images__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::ToolUseId => {
                            if tool_use_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("toolUseId"));
                            }
                            tool_use_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Content => {
                            if content__.is_some() {
                                return Err(serde::de::Error::duplicate_field("content"));
                            }
                            content__ = Some(map_.next_value()?);
                        }
                        GeneratedField::IsError => {
                            if is_error__.is_some() {
                                return Err(serde::de::Error::duplicate_field("isError"));
                            }
                            is_error__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Images => {
                            if images__.is_some() {
                                return Err(serde::de::Error::duplicate_field("images"));
                            }
                            images__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(ToolResult {
                    tool_use_id: tool_use_id__.unwrap_or_default(),
                    content: content__.unwrap_or_default(),
                    is_error: is_error__.unwrap_or_default(),
                    images: images__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ToolResult", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ToolStartDelta {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.tool_use_id.is_empty() {
            len += 1;
        }
        if !self.tool_name.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.ToolStartDelta", len)?;
        if !self.tool_use_id.is_empty() {
            struct_ser.serialize_field("toolUseId", &self.tool_use_id)?;
        }
        if !self.tool_name.is_empty() {
            struct_ser.serialize_field("toolName", &self.tool_name)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ToolStartDelta {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "tool_use_id",
            "toolUseId",
            "tool_name",
            "toolName",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            ToolUseId,
            ToolName,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "toolUseId" | "tool_use_id" => Ok(GeneratedField::ToolUseId),
                            "toolName" | "tool_name" => Ok(GeneratedField::ToolName),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ToolStartDelta;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ToolStartDelta")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ToolStartDelta, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut tool_use_id__ = None;
                let mut tool_name__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::ToolUseId => {
                            if tool_use_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("toolUseId"));
                            }
                            tool_use_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::ToolName => {
                            if tool_name__.is_some() {
                                return Err(serde::de::Error::duplicate_field("toolName"));
                            }
                            tool_name__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(ToolStartDelta {
                    tool_use_id: tool_use_id__.unwrap_or_default(),
                    tool_name: tool_name__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ToolStartDelta", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for ToolUse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.id.is_empty() {
            len += 1;
        }
        if !self.name.is_empty() {
            len += 1;
        }
        if !self.input_json.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.ToolUse", len)?;
        if !self.id.is_empty() {
            struct_ser.serialize_field("id", &self.id)?;
        }
        if !self.name.is_empty() {
            struct_ser.serialize_field("name", &self.name)?;
        }
        if !self.input_json.is_empty() {
            struct_ser.serialize_field("inputJson", &self.input_json)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for ToolUse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "id",
            "name",
            "input_json",
            "inputJson",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Id,
            Name,
            InputJson,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "id" => Ok(GeneratedField::Id),
                            "name" => Ok(GeneratedField::Name),
                            "inputJson" | "input_json" => Ok(GeneratedField::InputJson),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = ToolUse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.ToolUse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<ToolUse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut id__ = None;
                let mut name__ = None;
                let mut input_json__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Id => {
                            if id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("id"));
                            }
                            id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Name => {
                            if name__.is_some() {
                                return Err(serde::de::Error::duplicate_field("name"));
                            }
                            name__ = Some(map_.next_value()?);
                        }
                        GeneratedField::InputJson => {
                            if input_json__.is_some() {
                                return Err(serde::de::Error::duplicate_field("inputJson"));
                            }
                            input_json__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(ToolUse {
                    id: id__.unwrap_or_default(),
                    name: name__.unwrap_or_default(),
                    input_json: input_json__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.ToolUse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for TriggerControlUpdateRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.target_version.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.TriggerControlUpdateRequest", len)?;
        if !self.target_version.is_empty() {
            struct_ser.serialize_field("targetVersion", &self.target_version)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for TriggerControlUpdateRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "target_version",
            "targetVersion",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            TargetVersion,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "targetVersion" | "target_version" => Ok(GeneratedField::TargetVersion),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = TriggerControlUpdateRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.TriggerControlUpdateRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<TriggerControlUpdateRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut target_version__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::TargetVersion => {
                            if target_version__.is_some() {
                                return Err(serde::de::Error::duplicate_field("targetVersion"));
                            }
                            target_version__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(TriggerControlUpdateRequest {
                    target_version: target_version__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.TriggerControlUpdateRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for TriggerControlUpdateResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.status.is_some() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.TriggerControlUpdateResponse", len)?;
        if let Some(v) = self.status.as_ref() {
            struct_ser.serialize_field("status", v)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for TriggerControlUpdateResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "status",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Status,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "status" => Ok(GeneratedField::Status),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = TriggerControlUpdateResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.TriggerControlUpdateResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<TriggerControlUpdateResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut status__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Status => {
                            if status__.is_some() {
                                return Err(serde::de::Error::duplicate_field("status"));
                            }
                            status__ = map_.next_value()?;
                        }
                    }
                }
                Ok(TriggerControlUpdateResponse {
                    status: status__,
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.TriggerControlUpdateResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for TriggerWorkerUpdateRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.worker_ids.is_empty() {
            len += 1;
        }
        if !self.target_version.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.TriggerWorkerUpdateRequest", len)?;
        if !self.worker_ids.is_empty() {
            struct_ser.serialize_field("workerIds", &self.worker_ids)?;
        }
        if !self.target_version.is_empty() {
            struct_ser.serialize_field("targetVersion", &self.target_version)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for TriggerWorkerUpdateRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "worker_ids",
            "workerIds",
            "target_version",
            "targetVersion",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            WorkerIds,
            TargetVersion,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "workerIds" | "worker_ids" => Ok(GeneratedField::WorkerIds),
                            "targetVersion" | "target_version" => Ok(GeneratedField::TargetVersion),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = TriggerWorkerUpdateRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.TriggerWorkerUpdateRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<TriggerWorkerUpdateRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut worker_ids__ = None;
                let mut target_version__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::WorkerIds => {
                            if worker_ids__.is_some() {
                                return Err(serde::de::Error::duplicate_field("workerIds"));
                            }
                            worker_ids__ = Some(map_.next_value()?);
                        }
                        GeneratedField::TargetVersion => {
                            if target_version__.is_some() {
                                return Err(serde::de::Error::duplicate_field("targetVersion"));
                            }
                            target_version__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(TriggerWorkerUpdateRequest {
                    worker_ids: worker_ids__.unwrap_or_default(),
                    target_version: target_version__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.TriggerWorkerUpdateRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for TriggerWorkerUpdateResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.workers.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.TriggerWorkerUpdateResponse", len)?;
        if !self.workers.is_empty() {
            struct_ser.serialize_field("workers", &self.workers)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for TriggerWorkerUpdateResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "workers",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Workers,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "workers" => Ok(GeneratedField::Workers),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = TriggerWorkerUpdateResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.TriggerWorkerUpdateResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<TriggerWorkerUpdateResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut workers__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Workers => {
                            if workers__.is_some() {
                                return Err(serde::de::Error::duplicate_field("workers"));
                            }
                            workers__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(TriggerWorkerUpdateResponse {
                    workers: workers__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.TriggerWorkerUpdateResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for UpdatePhase {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let variant = match self {
            Self::Unspecified => "UPDATE_PHASE_UNSPECIFIED",
            Self::Idle => "UPDATE_PHASE_IDLE",
            Self::Checking => "UPDATE_PHASE_CHECKING",
            Self::Available => "UPDATE_PHASE_AVAILABLE",
            Self::Downloading => "UPDATE_PHASE_DOWNLOADING",
            Self::Updating => "UPDATE_PHASE_UPDATING",
            Self::Completed => "UPDATE_PHASE_COMPLETED",
            Self::Failed => "UPDATE_PHASE_FAILED",
        };
        serializer.serialize_str(variant)
    }
}
impl<'de> serde::Deserialize<'de> for UpdatePhase {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "UPDATE_PHASE_UNSPECIFIED",
            "UPDATE_PHASE_IDLE",
            "UPDATE_PHASE_CHECKING",
            "UPDATE_PHASE_AVAILABLE",
            "UPDATE_PHASE_DOWNLOADING",
            "UPDATE_PHASE_UPDATING",
            "UPDATE_PHASE_COMPLETED",
            "UPDATE_PHASE_FAILED",
        ];

        struct GeneratedVisitor;

        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = UpdatePhase;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(formatter, "expected one of: {:?}", &FIELDS)
            }

            fn visit_i64<E>(self, v: i64) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                i32::try_from(v)
                    .ok()
                    .and_then(|x| x.try_into().ok())
                    .ok_or_else(|| {
                        serde::de::Error::invalid_value(serde::de::Unexpected::Signed(v), &self)
                    })
            }

            fn visit_u64<E>(self, v: u64) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                i32::try_from(v)
                    .ok()
                    .and_then(|x| x.try_into().ok())
                    .ok_or_else(|| {
                        serde::de::Error::invalid_value(serde::de::Unexpected::Unsigned(v), &self)
                    })
            }

            fn visit_str<E>(self, value: &str) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                match value {
                    "UPDATE_PHASE_UNSPECIFIED" => Ok(UpdatePhase::Unspecified),
                    "UPDATE_PHASE_IDLE" => Ok(UpdatePhase::Idle),
                    "UPDATE_PHASE_CHECKING" => Ok(UpdatePhase::Checking),
                    "UPDATE_PHASE_AVAILABLE" => Ok(UpdatePhase::Available),
                    "UPDATE_PHASE_DOWNLOADING" => Ok(UpdatePhase::Downloading),
                    "UPDATE_PHASE_UPDATING" => Ok(UpdatePhase::Updating),
                    "UPDATE_PHASE_COMPLETED" => Ok(UpdatePhase::Completed),
                    "UPDATE_PHASE_FAILED" => Ok(UpdatePhase::Failed),
                    _ => Err(serde::de::Error::unknown_variant(value, FIELDS)),
                }
            }
        }
        deserializer.deserialize_any(GeneratedVisitor)
    }
}
impl serde::Serialize for UpdateSessionRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.session_id.is_empty() {
            len += 1;
        }
        if !self.title.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.UpdateSessionRequest", len)?;
        if !self.session_id.is_empty() {
            struct_ser.serialize_field("sessionId", &self.session_id)?;
        }
        if !self.title.is_empty() {
            struct_ser.serialize_field("title", &self.title)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for UpdateSessionRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "session_id",
            "sessionId",
            "title",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            SessionId,
            Title,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "sessionId" | "session_id" => Ok(GeneratedField::SessionId),
                            "title" => Ok(GeneratedField::Title),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = UpdateSessionRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.UpdateSessionRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<UpdateSessionRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut session_id__ = None;
                let mut title__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::SessionId => {
                            if session_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("sessionId"));
                            }
                            session_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Title => {
                            if title__.is_some() {
                                return Err(serde::de::Error::duplicate_field("title"));
                            }
                            title__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(UpdateSessionRequest {
                    session_id: session_id__.unwrap_or_default(),
                    title: title__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.UpdateSessionRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for UpdateSessionResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.summary.is_some() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.UpdateSessionResponse", len)?;
        if let Some(v) = self.summary.as_ref() {
            struct_ser.serialize_field("summary", v)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for UpdateSessionResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "summary",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Summary,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "summary" => Ok(GeneratedField::Summary),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = UpdateSessionResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.UpdateSessionResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<UpdateSessionResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut summary__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Summary => {
                            if summary__.is_some() {
                                return Err(serde::de::Error::duplicate_field("summary"));
                            }
                            summary__ = map_.next_value()?;
                        }
                    }
                }
                Ok(UpdateSessionResponse {
                    summary: summary__,
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.UpdateSessionResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for UpdateStatus {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.phase != 0 {
            len += 1;
        }
        if !self.current_version.is_empty() {
            len += 1;
        }
        if !self.target_version.is_empty() {
            len += 1;
        }
        if !self.latest_version.is_empty() {
            len += 1;
        }
        if !self.platform.is_empty() {
            len += 1;
        }
        if self.downloaded_bytes != 0 {
            len += 1;
        }
        if self.total_bytes != 0 {
            len += 1;
        }
        if self.progress_percent != 0. {
            len += 1;
        }
        if !self.message.is_empty() {
            len += 1;
        }
        if !self.error.is_empty() {
            len += 1;
        }
        if self.updated_at_unix_ms != 0 {
            len += 1;
        }
        if !self.commit.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.UpdateStatus", len)?;
        if self.phase != 0 {
            let v = UpdatePhase::try_from(self.phase)
                .map_err(|_| serde::ser::Error::custom(format!("Invalid variant {}", self.phase)))?;
            struct_ser.serialize_field("phase", &v)?;
        }
        if !self.current_version.is_empty() {
            struct_ser.serialize_field("currentVersion", &self.current_version)?;
        }
        if !self.target_version.is_empty() {
            struct_ser.serialize_field("targetVersion", &self.target_version)?;
        }
        if !self.latest_version.is_empty() {
            struct_ser.serialize_field("latestVersion", &self.latest_version)?;
        }
        if !self.platform.is_empty() {
            struct_ser.serialize_field("platform", &self.platform)?;
        }
        if self.downloaded_bytes != 0 {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("downloadedBytes", ToString::to_string(&self.downloaded_bytes).as_str())?;
        }
        if self.total_bytes != 0 {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("totalBytes", ToString::to_string(&self.total_bytes).as_str())?;
        }
        if self.progress_percent != 0. {
            struct_ser.serialize_field("progressPercent", &self.progress_percent)?;
        }
        if !self.message.is_empty() {
            struct_ser.serialize_field("message", &self.message)?;
        }
        if !self.error.is_empty() {
            struct_ser.serialize_field("error", &self.error)?;
        }
        if self.updated_at_unix_ms != 0 {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("updatedAtUnixMs", ToString::to_string(&self.updated_at_unix_ms).as_str())?;
        }
        if !self.commit.is_empty() {
            struct_ser.serialize_field("commit", &self.commit)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for UpdateStatus {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "phase",
            "current_version",
            "currentVersion",
            "target_version",
            "targetVersion",
            "latest_version",
            "latestVersion",
            "platform",
            "downloaded_bytes",
            "downloadedBytes",
            "total_bytes",
            "totalBytes",
            "progress_percent",
            "progressPercent",
            "message",
            "error",
            "updated_at_unix_ms",
            "updatedAtUnixMs",
            "commit",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Phase,
            CurrentVersion,
            TargetVersion,
            LatestVersion,
            Platform,
            DownloadedBytes,
            TotalBytes,
            ProgressPercent,
            Message,
            Error,
            UpdatedAtUnixMs,
            Commit,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "phase" => Ok(GeneratedField::Phase),
                            "currentVersion" | "current_version" => Ok(GeneratedField::CurrentVersion),
                            "targetVersion" | "target_version" => Ok(GeneratedField::TargetVersion),
                            "latestVersion" | "latest_version" => Ok(GeneratedField::LatestVersion),
                            "platform" => Ok(GeneratedField::Platform),
                            "downloadedBytes" | "downloaded_bytes" => Ok(GeneratedField::DownloadedBytes),
                            "totalBytes" | "total_bytes" => Ok(GeneratedField::TotalBytes),
                            "progressPercent" | "progress_percent" => Ok(GeneratedField::ProgressPercent),
                            "message" => Ok(GeneratedField::Message),
                            "error" => Ok(GeneratedField::Error),
                            "updatedAtUnixMs" | "updated_at_unix_ms" => Ok(GeneratedField::UpdatedAtUnixMs),
                            "commit" => Ok(GeneratedField::Commit),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = UpdateStatus;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.UpdateStatus")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<UpdateStatus, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut phase__ = None;
                let mut current_version__ = None;
                let mut target_version__ = None;
                let mut latest_version__ = None;
                let mut platform__ = None;
                let mut downloaded_bytes__ = None;
                let mut total_bytes__ = None;
                let mut progress_percent__ = None;
                let mut message__ = None;
                let mut error__ = None;
                let mut updated_at_unix_ms__ = None;
                let mut commit__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Phase => {
                            if phase__.is_some() {
                                return Err(serde::de::Error::duplicate_field("phase"));
                            }
                            phase__ = Some(map_.next_value::<UpdatePhase>()? as i32);
                        }
                        GeneratedField::CurrentVersion => {
                            if current_version__.is_some() {
                                return Err(serde::de::Error::duplicate_field("currentVersion"));
                            }
                            current_version__ = Some(map_.next_value()?);
                        }
                        GeneratedField::TargetVersion => {
                            if target_version__.is_some() {
                                return Err(serde::de::Error::duplicate_field("targetVersion"));
                            }
                            target_version__ = Some(map_.next_value()?);
                        }
                        GeneratedField::LatestVersion => {
                            if latest_version__.is_some() {
                                return Err(serde::de::Error::duplicate_field("latestVersion"));
                            }
                            latest_version__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Platform => {
                            if platform__.is_some() {
                                return Err(serde::de::Error::duplicate_field("platform"));
                            }
                            platform__ = Some(map_.next_value()?);
                        }
                        GeneratedField::DownloadedBytes => {
                            if downloaded_bytes__.is_some() {
                                return Err(serde::de::Error::duplicate_field("downloadedBytes"));
                            }
                            downloaded_bytes__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::TotalBytes => {
                            if total_bytes__.is_some() {
                                return Err(serde::de::Error::duplicate_field("totalBytes"));
                            }
                            total_bytes__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::ProgressPercent => {
                            if progress_percent__.is_some() {
                                return Err(serde::de::Error::duplicate_field("progressPercent"));
                            }
                            progress_percent__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::Message => {
                            if message__.is_some() {
                                return Err(serde::de::Error::duplicate_field("message"));
                            }
                            message__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Error => {
                            if error__.is_some() {
                                return Err(serde::de::Error::duplicate_field("error"));
                            }
                            error__ = Some(map_.next_value()?);
                        }
                        GeneratedField::UpdatedAtUnixMs => {
                            if updated_at_unix_ms__.is_some() {
                                return Err(serde::de::Error::duplicate_field("updatedAtUnixMs"));
                            }
                            updated_at_unix_ms__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::Commit => {
                            if commit__.is_some() {
                                return Err(serde::de::Error::duplicate_field("commit"));
                            }
                            commit__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(UpdateStatus {
                    phase: phase__.unwrap_or_default(),
                    current_version: current_version__.unwrap_or_default(),
                    target_version: target_version__.unwrap_or_default(),
                    latest_version: latest_version__.unwrap_or_default(),
                    platform: platform__.unwrap_or_default(),
                    downloaded_bytes: downloaded_bytes__.unwrap_or_default(),
                    total_bytes: total_bytes__.unwrap_or_default(),
                    progress_percent: progress_percent__.unwrap_or_default(),
                    message: message__.unwrap_or_default(),
                    error: error__.unwrap_or_default(),
                    updated_at_unix_ms: updated_at_unix_ms__.unwrap_or_default(),
                    commit: commit__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.UpdateStatus", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for UpsertEnvTemplateRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.template.is_some() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.UpsertEnvTemplateRequest", len)?;
        if let Some(v) = self.template.as_ref() {
            struct_ser.serialize_field("template", v)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for UpsertEnvTemplateRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "template",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Template,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "template" => Ok(GeneratedField::Template),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = UpsertEnvTemplateRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.UpsertEnvTemplateRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<UpsertEnvTemplateRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut template__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Template => {
                            if template__.is_some() {
                                return Err(serde::de::Error::duplicate_field("template"));
                            }
                            template__ = map_.next_value()?;
                        }
                    }
                }
                Ok(UpsertEnvTemplateRequest {
                    template: template__,
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.UpsertEnvTemplateRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for UpsertEnvTemplateResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.template.is_some() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.UpsertEnvTemplateResponse", len)?;
        if let Some(v) = self.template.as_ref() {
            struct_ser.serialize_field("template", v)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for UpsertEnvTemplateResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "template",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Template,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "template" => Ok(GeneratedField::Template),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = UpsertEnvTemplateResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.UpsertEnvTemplateResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<UpsertEnvTemplateResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut template__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Template => {
                            if template__.is_some() {
                                return Err(serde::de::Error::duplicate_field("template"));
                            }
                            template__ = map_.next_value()?;
                        }
                    }
                }
                Ok(UpsertEnvTemplateResponse {
                    template: template__,
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.UpsertEnvTemplateResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for UpsertK8sClusterRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.cluster.is_some() {
            len += 1;
        }
        if self.kubeconfig_yaml.is_some() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.UpsertK8sClusterRequest", len)?;
        if let Some(v) = self.cluster.as_ref() {
            struct_ser.serialize_field("cluster", v)?;
        }
        if let Some(v) = self.kubeconfig_yaml.as_ref() {
            struct_ser.serialize_field("kubeconfigYaml", v)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for UpsertK8sClusterRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "cluster",
            "kubeconfig_yaml",
            "kubeconfigYaml",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Cluster,
            KubeconfigYaml,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "cluster" => Ok(GeneratedField::Cluster),
                            "kubeconfigYaml" | "kubeconfig_yaml" => Ok(GeneratedField::KubeconfigYaml),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = UpsertK8sClusterRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.UpsertK8sClusterRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<UpsertK8sClusterRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut cluster__ = None;
                let mut kubeconfig_yaml__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Cluster => {
                            if cluster__.is_some() {
                                return Err(serde::de::Error::duplicate_field("cluster"));
                            }
                            cluster__ = map_.next_value()?;
                        }
                        GeneratedField::KubeconfigYaml => {
                            if kubeconfig_yaml__.is_some() {
                                return Err(serde::de::Error::duplicate_field("kubeconfigYaml"));
                            }
                            kubeconfig_yaml__ = map_.next_value()?;
                        }
                    }
                }
                Ok(UpsertK8sClusterRequest {
                    cluster: cluster__,
                    kubeconfig_yaml: kubeconfig_yaml__,
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.UpsertK8sClusterRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for UpsertK8sClusterResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.cluster.is_some() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.UpsertK8sClusterResponse", len)?;
        if let Some(v) = self.cluster.as_ref() {
            struct_ser.serialize_field("cluster", v)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for UpsertK8sClusterResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "cluster",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Cluster,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "cluster" => Ok(GeneratedField::Cluster),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = UpsertK8sClusterResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.UpsertK8sClusterResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<UpsertK8sClusterResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut cluster__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Cluster => {
                            if cluster__.is_some() {
                                return Err(serde::de::Error::duplicate_field("cluster"));
                            }
                            cluster__ = map_.next_value()?;
                        }
                    }
                }
                Ok(UpsertK8sClusterResponse {
                    cluster: cluster__,
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.UpsertK8sClusterResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for UpsertMcpServerRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.mcp_server.is_some() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.UpsertMcpServerRequest", len)?;
        if let Some(v) = self.mcp_server.as_ref() {
            struct_ser.serialize_field("mcpServer", v)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for UpsertMcpServerRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "mcp_server",
            "mcpServer",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            McpServer,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "mcpServer" | "mcp_server" => Ok(GeneratedField::McpServer),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = UpsertMcpServerRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.UpsertMcpServerRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<UpsertMcpServerRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut mcp_server__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::McpServer => {
                            if mcp_server__.is_some() {
                                return Err(serde::de::Error::duplicate_field("mcpServer"));
                            }
                            mcp_server__ = map_.next_value()?;
                        }
                    }
                }
                Ok(UpsertMcpServerRequest {
                    mcp_server: mcp_server__,
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.UpsertMcpServerRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for UpsertMcpServerResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.mcp_server.is_some() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.UpsertMcpServerResponse", len)?;
        if let Some(v) = self.mcp_server.as_ref() {
            struct_ser.serialize_field("mcpServer", v)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for UpsertMcpServerResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "mcp_server",
            "mcpServer",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            McpServer,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "mcpServer" | "mcp_server" => Ok(GeneratedField::McpServer),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = UpsertMcpServerResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.UpsertMcpServerResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<UpsertMcpServerResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut mcp_server__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::McpServer => {
                            if mcp_server__.is_some() {
                                return Err(serde::de::Error::duplicate_field("mcpServer"));
                            }
                            mcp_server__ = map_.next_value()?;
                        }
                    }
                }
                Ok(UpsertMcpServerResponse {
                    mcp_server: mcp_server__,
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.UpsertMcpServerResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for UpsertMemoryRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.project_id.is_empty() {
            len += 1;
        }
        if self.memory.is_some() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.UpsertMemoryRequest", len)?;
        if !self.project_id.is_empty() {
            struct_ser.serialize_field("projectId", &self.project_id)?;
        }
        if let Some(v) = self.memory.as_ref() {
            struct_ser.serialize_field("memory", v)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for UpsertMemoryRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "project_id",
            "projectId",
            "memory",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            ProjectId,
            Memory,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "projectId" | "project_id" => Ok(GeneratedField::ProjectId),
                            "memory" => Ok(GeneratedField::Memory),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = UpsertMemoryRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.UpsertMemoryRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<UpsertMemoryRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut project_id__ = None;
                let mut memory__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::ProjectId => {
                            if project_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("projectId"));
                            }
                            project_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Memory => {
                            if memory__.is_some() {
                                return Err(serde::de::Error::duplicate_field("memory"));
                            }
                            memory__ = map_.next_value()?;
                        }
                    }
                }
                Ok(UpsertMemoryRequest {
                    project_id: project_id__.unwrap_or_default(),
                    memory: memory__,
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.UpsertMemoryRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for UpsertMemoryResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.memory.is_some() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.UpsertMemoryResponse", len)?;
        if let Some(v) = self.memory.as_ref() {
            struct_ser.serialize_field("memory", v)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for UpsertMemoryResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "memory",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Memory,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "memory" => Ok(GeneratedField::Memory),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = UpsertMemoryResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.UpsertMemoryResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<UpsertMemoryResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut memory__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Memory => {
                            if memory__.is_some() {
                                return Err(serde::de::Error::duplicate_field("memory"));
                            }
                            memory__ = map_.next_value()?;
                        }
                    }
                }
                Ok(UpsertMemoryResponse {
                    memory: memory__,
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.UpsertMemoryResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for UpsertModelProfileRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.profile.is_some() {
            len += 1;
        }
        if self.api_key.is_some() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.UpsertModelProfileRequest", len)?;
        if let Some(v) = self.profile.as_ref() {
            struct_ser.serialize_field("profile", v)?;
        }
        if let Some(v) = self.api_key.as_ref() {
            struct_ser.serialize_field("apiKey", v)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for UpsertModelProfileRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "profile",
            "api_key",
            "apiKey",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Profile,
            ApiKey,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "profile" => Ok(GeneratedField::Profile),
                            "apiKey" | "api_key" => Ok(GeneratedField::ApiKey),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = UpsertModelProfileRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.UpsertModelProfileRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<UpsertModelProfileRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut profile__ = None;
                let mut api_key__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Profile => {
                            if profile__.is_some() {
                                return Err(serde::de::Error::duplicate_field("profile"));
                            }
                            profile__ = map_.next_value()?;
                        }
                        GeneratedField::ApiKey => {
                            if api_key__.is_some() {
                                return Err(serde::de::Error::duplicate_field("apiKey"));
                            }
                            api_key__ = map_.next_value()?;
                        }
                    }
                }
                Ok(UpsertModelProfileRequest {
                    profile: profile__,
                    api_key: api_key__,
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.UpsertModelProfileRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for UpsertModelProfileResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.profile.is_some() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.UpsertModelProfileResponse", len)?;
        if let Some(v) = self.profile.as_ref() {
            struct_ser.serialize_field("profile", v)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for UpsertModelProfileResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "profile",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Profile,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "profile" => Ok(GeneratedField::Profile),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = UpsertModelProfileResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.UpsertModelProfileResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<UpsertModelProfileResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut profile__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Profile => {
                            if profile__.is_some() {
                                return Err(serde::de::Error::duplicate_field("profile"));
                            }
                            profile__ = map_.next_value()?;
                        }
                    }
                }
                Ok(UpsertModelProfileResponse {
                    profile: profile__,
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.UpsertModelProfileResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for UpsertProjectRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.project.is_some() {
            len += 1;
        }
        if self.git_secret.is_some() {
            len += 1;
        }
        if !self.update_fields.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.UpsertProjectRequest", len)?;
        if let Some(v) = self.project.as_ref() {
            struct_ser.serialize_field("project", v)?;
        }
        if let Some(v) = self.git_secret.as_ref() {
            struct_ser.serialize_field("gitSecret", v)?;
        }
        if !self.update_fields.is_empty() {
            struct_ser.serialize_field("updateFields", &self.update_fields)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for UpsertProjectRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "project",
            "git_secret",
            "gitSecret",
            "update_fields",
            "updateFields",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Project,
            GitSecret,
            UpdateFields,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "project" => Ok(GeneratedField::Project),
                            "gitSecret" | "git_secret" => Ok(GeneratedField::GitSecret),
                            "updateFields" | "update_fields" => Ok(GeneratedField::UpdateFields),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = UpsertProjectRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.UpsertProjectRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<UpsertProjectRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut project__ = None;
                let mut git_secret__ = None;
                let mut update_fields__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Project => {
                            if project__.is_some() {
                                return Err(serde::de::Error::duplicate_field("project"));
                            }
                            project__ = map_.next_value()?;
                        }
                        GeneratedField::GitSecret => {
                            if git_secret__.is_some() {
                                return Err(serde::de::Error::duplicate_field("gitSecret"));
                            }
                            git_secret__ = map_.next_value()?;
                        }
                        GeneratedField::UpdateFields => {
                            if update_fields__.is_some() {
                                return Err(serde::de::Error::duplicate_field("updateFields"));
                            }
                            update_fields__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(UpsertProjectRequest {
                    project: project__,
                    git_secret: git_secret__,
                    update_fields: update_fields__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.UpsertProjectRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for UpsertProjectResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.project.is_some() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.UpsertProjectResponse", len)?;
        if let Some(v) = self.project.as_ref() {
            struct_ser.serialize_field("project", v)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for UpsertProjectResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "project",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Project,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "project" => Ok(GeneratedField::Project),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = UpsertProjectResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.UpsertProjectResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<UpsertProjectResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut project__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Project => {
                            if project__.is_some() {
                                return Err(serde::de::Error::duplicate_field("project"));
                            }
                            project__ = map_.next_value()?;
                        }
                    }
                }
                Ok(UpsertProjectResponse {
                    project: project__,
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.UpsertProjectResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for UpsertSkillRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.project_id.is_empty() {
            len += 1;
        }
        if self.skill.is_some() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.UpsertSkillRequest", len)?;
        if !self.project_id.is_empty() {
            struct_ser.serialize_field("projectId", &self.project_id)?;
        }
        if let Some(v) = self.skill.as_ref() {
            struct_ser.serialize_field("skill", v)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for UpsertSkillRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "project_id",
            "projectId",
            "skill",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            ProjectId,
            Skill,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "projectId" | "project_id" => Ok(GeneratedField::ProjectId),
                            "skill" => Ok(GeneratedField::Skill),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = UpsertSkillRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.UpsertSkillRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<UpsertSkillRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut project_id__ = None;
                let mut skill__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::ProjectId => {
                            if project_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("projectId"));
                            }
                            project_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Skill => {
                            if skill__.is_some() {
                                return Err(serde::de::Error::duplicate_field("skill"));
                            }
                            skill__ = map_.next_value()?;
                        }
                    }
                }
                Ok(UpsertSkillRequest {
                    project_id: project_id__.unwrap_or_default(),
                    skill: skill__,
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.UpsertSkillRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for UpsertSkillResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.skill.is_some() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.UpsertSkillResponse", len)?;
        if let Some(v) = self.skill.as_ref() {
            struct_ser.serialize_field("skill", v)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for UpsertSkillResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "skill",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Skill,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "skill" => Ok(GeneratedField::Skill),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = UpsertSkillResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.UpsertSkillResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<UpsertSkillResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut skill__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Skill => {
                            if skill__.is_some() {
                                return Err(serde::de::Error::duplicate_field("skill"));
                            }
                            skill__ = map_.next_value()?;
                        }
                    }
                }
                Ok(UpsertSkillResponse {
                    skill: skill__,
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.UpsertSkillResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for UpsertSshHostRequest {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.host.is_some() {
            len += 1;
        }
        if self.private_key.is_some() {
            len += 1;
        }
        if self.password.is_some() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.UpsertSshHostRequest", len)?;
        if let Some(v) = self.host.as_ref() {
            struct_ser.serialize_field("host", v)?;
        }
        if let Some(v) = self.private_key.as_ref() {
            struct_ser.serialize_field("privateKey", v)?;
        }
        if let Some(v) = self.password.as_ref() {
            struct_ser.serialize_field("password", v)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for UpsertSshHostRequest {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "host",
            "private_key",
            "privateKey",
            "password",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Host,
            PrivateKey,
            Password,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "host" => Ok(GeneratedField::Host),
                            "privateKey" | "private_key" => Ok(GeneratedField::PrivateKey),
                            "password" => Ok(GeneratedField::Password),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = UpsertSshHostRequest;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.UpsertSshHostRequest")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<UpsertSshHostRequest, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut host__ = None;
                let mut private_key__ = None;
                let mut password__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Host => {
                            if host__.is_some() {
                                return Err(serde::de::Error::duplicate_field("host"));
                            }
                            host__ = map_.next_value()?;
                        }
                        GeneratedField::PrivateKey => {
                            if private_key__.is_some() {
                                return Err(serde::de::Error::duplicate_field("privateKey"));
                            }
                            private_key__ = map_.next_value()?;
                        }
                        GeneratedField::Password => {
                            if password__.is_some() {
                                return Err(serde::de::Error::duplicate_field("password"));
                            }
                            password__ = map_.next_value()?;
                        }
                    }
                }
                Ok(UpsertSshHostRequest {
                    host: host__,
                    private_key: private_key__,
                    password: password__,
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.UpsertSshHostRequest", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for UpsertSshHostResponse {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.host.is_some() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.UpsertSshHostResponse", len)?;
        if let Some(v) = self.host.as_ref() {
            struct_ser.serialize_field("host", v)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for UpsertSshHostResponse {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "host",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Host,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "host" => Ok(GeneratedField::Host),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = UpsertSshHostResponse;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.UpsertSshHostResponse")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<UpsertSshHostResponse, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut host__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Host => {
                            if host__.is_some() {
                                return Err(serde::de::Error::duplicate_field("host"));
                            }
                            host__ = map_.next_value()?;
                        }
                    }
                }
                Ok(UpsertSshHostResponse {
                    host: host__,
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.UpsertSshHostResponse", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for UsageCategory {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let variant = match self {
            Self::Unspecified => "USAGE_CATEGORY_UNSPECIFIED",
            Self::Main => "USAGE_CATEGORY_MAIN",
            Self::Memory => "USAGE_CATEGORY_MEMORY",
            Self::Compaction => "USAGE_CATEGORY_COMPACTION",
            Self::Title => "USAGE_CATEGORY_TITLE",
            Self::Workflow => "USAGE_CATEGORY_WORKFLOW",
            Self::Subagent => "USAGE_CATEGORY_SUBAGENT",
            Self::Teammate => "USAGE_CATEGORY_TEAMMATE",
            Self::Evaluator => "USAGE_CATEGORY_EVALUATOR",
        };
        serializer.serialize_str(variant)
    }
}
impl<'de> serde::Deserialize<'de> for UsageCategory {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "USAGE_CATEGORY_UNSPECIFIED",
            "USAGE_CATEGORY_MAIN",
            "USAGE_CATEGORY_MEMORY",
            "USAGE_CATEGORY_COMPACTION",
            "USAGE_CATEGORY_TITLE",
            "USAGE_CATEGORY_WORKFLOW",
            "USAGE_CATEGORY_SUBAGENT",
            "USAGE_CATEGORY_TEAMMATE",
            "USAGE_CATEGORY_EVALUATOR",
        ];

        struct GeneratedVisitor;

        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = UsageCategory;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(formatter, "expected one of: {:?}", &FIELDS)
            }

            fn visit_i64<E>(self, v: i64) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                i32::try_from(v)
                    .ok()
                    .and_then(|x| x.try_into().ok())
                    .ok_or_else(|| {
                        serde::de::Error::invalid_value(serde::de::Unexpected::Signed(v), &self)
                    })
            }

            fn visit_u64<E>(self, v: u64) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                i32::try_from(v)
                    .ok()
                    .and_then(|x| x.try_into().ok())
                    .ok_or_else(|| {
                        serde::de::Error::invalid_value(serde::de::Unexpected::Unsigned(v), &self)
                    })
            }

            fn visit_str<E>(self, value: &str) -> std::result::Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                match value {
                    "USAGE_CATEGORY_UNSPECIFIED" => Ok(UsageCategory::Unspecified),
                    "USAGE_CATEGORY_MAIN" => Ok(UsageCategory::Main),
                    "USAGE_CATEGORY_MEMORY" => Ok(UsageCategory::Memory),
                    "USAGE_CATEGORY_COMPACTION" => Ok(UsageCategory::Compaction),
                    "USAGE_CATEGORY_TITLE" => Ok(UsageCategory::Title),
                    "USAGE_CATEGORY_WORKFLOW" => Ok(UsageCategory::Workflow),
                    "USAGE_CATEGORY_SUBAGENT" => Ok(UsageCategory::Subagent),
                    "USAGE_CATEGORY_TEAMMATE" => Ok(UsageCategory::Teammate),
                    "USAGE_CATEGORY_EVALUATOR" => Ok(UsageCategory::Evaluator),
                    _ => Err(serde::de::Error::unknown_variant(value, FIELDS)),
                }
            }
        }
        deserializer.deserialize_any(GeneratedVisitor)
    }
}
impl serde::Serialize for UsageRecord {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.id.is_empty() {
            len += 1;
        }
        if self.category != 0 {
            len += 1;
        }
        if !self.provider_name.is_empty() {
            len += 1;
        }
        if !self.model.is_empty() {
            len += 1;
        }
        if self.usage.is_some() {
            len += 1;
        }
        if self.recorded_at_unix_ms != 0 {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.UsageRecord", len)?;
        if !self.id.is_empty() {
            struct_ser.serialize_field("id", &self.id)?;
        }
        if self.category != 0 {
            let v = UsageCategory::try_from(self.category)
                .map_err(|_| serde::ser::Error::custom(format!("Invalid variant {}", self.category)))?;
            struct_ser.serialize_field("category", &v)?;
        }
        if !self.provider_name.is_empty() {
            struct_ser.serialize_field("providerName", &self.provider_name)?;
        }
        if !self.model.is_empty() {
            struct_ser.serialize_field("model", &self.model)?;
        }
        if let Some(v) = self.usage.as_ref() {
            struct_ser.serialize_field("usage", v)?;
        }
        if self.recorded_at_unix_ms != 0 {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("recordedAtUnixMs", ToString::to_string(&self.recorded_at_unix_ms).as_str())?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for UsageRecord {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "id",
            "category",
            "provider_name",
            "providerName",
            "model",
            "usage",
            "recorded_at_unix_ms",
            "recordedAtUnixMs",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Id,
            Category,
            ProviderName,
            Model,
            Usage,
            RecordedAtUnixMs,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "id" => Ok(GeneratedField::Id),
                            "category" => Ok(GeneratedField::Category),
                            "providerName" | "provider_name" => Ok(GeneratedField::ProviderName),
                            "model" => Ok(GeneratedField::Model),
                            "usage" => Ok(GeneratedField::Usage),
                            "recordedAtUnixMs" | "recorded_at_unix_ms" => Ok(GeneratedField::RecordedAtUnixMs),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = UsageRecord;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.UsageRecord")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<UsageRecord, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut id__ = None;
                let mut category__ = None;
                let mut provider_name__ = None;
                let mut model__ = None;
                let mut usage__ = None;
                let mut recorded_at_unix_ms__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Id => {
                            if id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("id"));
                            }
                            id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Category => {
                            if category__.is_some() {
                                return Err(serde::de::Error::duplicate_field("category"));
                            }
                            category__ = Some(map_.next_value::<UsageCategory>()? as i32);
                        }
                        GeneratedField::ProviderName => {
                            if provider_name__.is_some() {
                                return Err(serde::de::Error::duplicate_field("providerName"));
                            }
                            provider_name__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Model => {
                            if model__.is_some() {
                                return Err(serde::de::Error::duplicate_field("model"));
                            }
                            model__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Usage => {
                            if usage__.is_some() {
                                return Err(serde::de::Error::duplicate_field("usage"));
                            }
                            usage__ = map_.next_value()?;
                        }
                        GeneratedField::RecordedAtUnixMs => {
                            if recorded_at_unix_ms__.is_some() {
                                return Err(serde::de::Error::duplicate_field("recordedAtUnixMs"));
                            }
                            recorded_at_unix_ms__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                    }
                }
                Ok(UsageRecord {
                    id: id__.unwrap_or_default(),
                    category: category__.unwrap_or_default(),
                    provider_name: provider_name__.unwrap_or_default(),
                    model: model__.unwrap_or_default(),
                    usage: usage__,
                    recorded_at_unix_ms: recorded_at_unix_ms__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.UsageRecord", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for WelcomeAck {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.api_version.is_empty() {
            len += 1;
        }
        if !self.instance_id.is_empty() {
            len += 1;
        }
        if self.heartbeat_interval_sec != 0 {
            len += 1;
        }
        if self.supports_run_ack {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.WelcomeAck", len)?;
        if !self.api_version.is_empty() {
            struct_ser.serialize_field("apiVersion", &self.api_version)?;
        }
        if !self.instance_id.is_empty() {
            struct_ser.serialize_field("instanceId", &self.instance_id)?;
        }
        if self.heartbeat_interval_sec != 0 {
            struct_ser.serialize_field("heartbeatIntervalSec", &self.heartbeat_interval_sec)?;
        }
        if self.supports_run_ack {
            struct_ser.serialize_field("supportsRunAck", &self.supports_run_ack)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for WelcomeAck {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "api_version",
            "apiVersion",
            "instance_id",
            "instanceId",
            "heartbeat_interval_sec",
            "heartbeatIntervalSec",
            "supports_run_ack",
            "supportsRunAck",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            ApiVersion,
            InstanceId,
            HeartbeatIntervalSec,
            SupportsRunAck,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "apiVersion" | "api_version" => Ok(GeneratedField::ApiVersion),
                            "instanceId" | "instance_id" => Ok(GeneratedField::InstanceId),
                            "heartbeatIntervalSec" | "heartbeat_interval_sec" => Ok(GeneratedField::HeartbeatIntervalSec),
                            "supportsRunAck" | "supports_run_ack" => Ok(GeneratedField::SupportsRunAck),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = WelcomeAck;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.WelcomeAck")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<WelcomeAck, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut api_version__ = None;
                let mut instance_id__ = None;
                let mut heartbeat_interval_sec__ = None;
                let mut supports_run_ack__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::ApiVersion => {
                            if api_version__.is_some() {
                                return Err(serde::de::Error::duplicate_field("apiVersion"));
                            }
                            api_version__ = Some(map_.next_value()?);
                        }
                        GeneratedField::InstanceId => {
                            if instance_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("instanceId"));
                            }
                            instance_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::HeartbeatIntervalSec => {
                            if heartbeat_interval_sec__.is_some() {
                                return Err(serde::de::Error::duplicate_field("heartbeatIntervalSec"));
                            }
                            heartbeat_interval_sec__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::SupportsRunAck => {
                            if supports_run_ack__.is_some() {
                                return Err(serde::de::Error::duplicate_field("supportsRunAck"));
                            }
                            supports_run_ack__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(WelcomeAck {
                    api_version: api_version__.unwrap_or_default(),
                    instance_id: instance_id__.unwrap_or_default(),
                    heartbeat_interval_sec: heartbeat_interval_sec__.unwrap_or_default(),
                    supports_run_ack: supports_run_ack__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.WelcomeAck", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for WorkerHeartbeat {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.worker_id.is_empty() {
            len += 1;
        }
        if !self.active_run_ids.is_empty() {
            len += 1;
        }
        if self.cpu_percent != 0. {
            len += 1;
        }
        if self.memory_bytes != 0 {
            len += 1;
        }
        if self.timestamp_unix_ms != 0 {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.WorkerHeartbeat", len)?;
        if !self.worker_id.is_empty() {
            struct_ser.serialize_field("workerId", &self.worker_id)?;
        }
        if !self.active_run_ids.is_empty() {
            struct_ser.serialize_field("activeRunIds", &self.active_run_ids)?;
        }
        if self.cpu_percent != 0. {
            struct_ser.serialize_field("cpuPercent", &self.cpu_percent)?;
        }
        if self.memory_bytes != 0 {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("memoryBytes", ToString::to_string(&self.memory_bytes).as_str())?;
        }
        if self.timestamp_unix_ms != 0 {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("timestampUnixMs", ToString::to_string(&self.timestamp_unix_ms).as_str())?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for WorkerHeartbeat {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "worker_id",
            "workerId",
            "active_run_ids",
            "activeRunIds",
            "cpu_percent",
            "cpuPercent",
            "memory_bytes",
            "memoryBytes",
            "timestamp_unix_ms",
            "timestampUnixMs",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            WorkerId,
            ActiveRunIds,
            CpuPercent,
            MemoryBytes,
            TimestampUnixMs,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "workerId" | "worker_id" => Ok(GeneratedField::WorkerId),
                            "activeRunIds" | "active_run_ids" => Ok(GeneratedField::ActiveRunIds),
                            "cpuPercent" | "cpu_percent" => Ok(GeneratedField::CpuPercent),
                            "memoryBytes" | "memory_bytes" => Ok(GeneratedField::MemoryBytes),
                            "timestampUnixMs" | "timestamp_unix_ms" => Ok(GeneratedField::TimestampUnixMs),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = WorkerHeartbeat;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.WorkerHeartbeat")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<WorkerHeartbeat, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut worker_id__ = None;
                let mut active_run_ids__ = None;
                let mut cpu_percent__ = None;
                let mut memory_bytes__ = None;
                let mut timestamp_unix_ms__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::WorkerId => {
                            if worker_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("workerId"));
                            }
                            worker_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::ActiveRunIds => {
                            if active_run_ids__.is_some() {
                                return Err(serde::de::Error::duplicate_field("activeRunIds"));
                            }
                            active_run_ids__ = Some(map_.next_value()?);
                        }
                        GeneratedField::CpuPercent => {
                            if cpu_percent__.is_some() {
                                return Err(serde::de::Error::duplicate_field("cpuPercent"));
                            }
                            cpu_percent__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::MemoryBytes => {
                            if memory_bytes__.is_some() {
                                return Err(serde::de::Error::duplicate_field("memoryBytes"));
                            }
                            memory_bytes__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::TimestampUnixMs => {
                            if timestamp_unix_ms__.is_some() {
                                return Err(serde::de::Error::duplicate_field("timestampUnixMs"));
                            }
                            timestamp_unix_ms__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                    }
                }
                Ok(WorkerHeartbeat {
                    worker_id: worker_id__.unwrap_or_default(),
                    active_run_ids: active_run_ids__.unwrap_or_default(),
                    cpu_percent: cpu_percent__.unwrap_or_default(),
                    memory_bytes: memory_bytes__.unwrap_or_default(),
                    timestamp_unix_ms: timestamp_unix_ms__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.WorkerHeartbeat", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for WorkerHello {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.worker_id.is_empty() {
            len += 1;
        }
        if !self.hostname.is_empty() {
            len += 1;
        }
        if !self.os.is_empty() {
            len += 1;
        }
        if !self.arch.is_empty() {
            len += 1;
        }
        if !self.labels.is_empty() {
            len += 1;
        }
        if self.max_concurrency != 0 {
            len += 1;
        }
        if !self.api_version.is_empty() {
            len += 1;
        }
        if !self.build_version.is_empty() {
            len += 1;
        }
        if !self.oneshot_run_id.is_empty() {
            len += 1;
        }
        if !self.auth_token.is_empty() {
            len += 1;
        }
        if !self.build_commit.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.WorkerHello", len)?;
        if !self.worker_id.is_empty() {
            struct_ser.serialize_field("workerId", &self.worker_id)?;
        }
        if !self.hostname.is_empty() {
            struct_ser.serialize_field("hostname", &self.hostname)?;
        }
        if !self.os.is_empty() {
            struct_ser.serialize_field("os", &self.os)?;
        }
        if !self.arch.is_empty() {
            struct_ser.serialize_field("arch", &self.arch)?;
        }
        if !self.labels.is_empty() {
            struct_ser.serialize_field("labels", &self.labels)?;
        }
        if self.max_concurrency != 0 {
            struct_ser.serialize_field("maxConcurrency", &self.max_concurrency)?;
        }
        if !self.api_version.is_empty() {
            struct_ser.serialize_field("apiVersion", &self.api_version)?;
        }
        if !self.build_version.is_empty() {
            struct_ser.serialize_field("buildVersion", &self.build_version)?;
        }
        if !self.oneshot_run_id.is_empty() {
            struct_ser.serialize_field("oneshotRunId", &self.oneshot_run_id)?;
        }
        if !self.auth_token.is_empty() {
            struct_ser.serialize_field("authToken", &self.auth_token)?;
        }
        if !self.build_commit.is_empty() {
            struct_ser.serialize_field("buildCommit", &self.build_commit)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for WorkerHello {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "worker_id",
            "workerId",
            "hostname",
            "os",
            "arch",
            "labels",
            "max_concurrency",
            "maxConcurrency",
            "api_version",
            "apiVersion",
            "build_version",
            "buildVersion",
            "oneshot_run_id",
            "oneshotRunId",
            "auth_token",
            "authToken",
            "build_commit",
            "buildCommit",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            WorkerId,
            Hostname,
            Os,
            Arch,
            Labels,
            MaxConcurrency,
            ApiVersion,
            BuildVersion,
            OneshotRunId,
            AuthToken,
            BuildCommit,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "workerId" | "worker_id" => Ok(GeneratedField::WorkerId),
                            "hostname" => Ok(GeneratedField::Hostname),
                            "os" => Ok(GeneratedField::Os),
                            "arch" => Ok(GeneratedField::Arch),
                            "labels" => Ok(GeneratedField::Labels),
                            "maxConcurrency" | "max_concurrency" => Ok(GeneratedField::MaxConcurrency),
                            "apiVersion" | "api_version" => Ok(GeneratedField::ApiVersion),
                            "buildVersion" | "build_version" => Ok(GeneratedField::BuildVersion),
                            "oneshotRunId" | "oneshot_run_id" => Ok(GeneratedField::OneshotRunId),
                            "authToken" | "auth_token" => Ok(GeneratedField::AuthToken),
                            "buildCommit" | "build_commit" => Ok(GeneratedField::BuildCommit),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = WorkerHello;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.WorkerHello")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<WorkerHello, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut worker_id__ = None;
                let mut hostname__ = None;
                let mut os__ = None;
                let mut arch__ = None;
                let mut labels__ = None;
                let mut max_concurrency__ = None;
                let mut api_version__ = None;
                let mut build_version__ = None;
                let mut oneshot_run_id__ = None;
                let mut auth_token__ = None;
                let mut build_commit__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::WorkerId => {
                            if worker_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("workerId"));
                            }
                            worker_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Hostname => {
                            if hostname__.is_some() {
                                return Err(serde::de::Error::duplicate_field("hostname"));
                            }
                            hostname__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Os => {
                            if os__.is_some() {
                                return Err(serde::de::Error::duplicate_field("os"));
                            }
                            os__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Arch => {
                            if arch__.is_some() {
                                return Err(serde::de::Error::duplicate_field("arch"));
                            }
                            arch__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Labels => {
                            if labels__.is_some() {
                                return Err(serde::de::Error::duplicate_field("labels"));
                            }
                            labels__ = Some(
                                map_.next_value::<std::collections::HashMap<_, _>>()?
                            );
                        }
                        GeneratedField::MaxConcurrency => {
                            if max_concurrency__.is_some() {
                                return Err(serde::de::Error::duplicate_field("maxConcurrency"));
                            }
                            max_concurrency__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::ApiVersion => {
                            if api_version__.is_some() {
                                return Err(serde::de::Error::duplicate_field("apiVersion"));
                            }
                            api_version__ = Some(map_.next_value()?);
                        }
                        GeneratedField::BuildVersion => {
                            if build_version__.is_some() {
                                return Err(serde::de::Error::duplicate_field("buildVersion"));
                            }
                            build_version__ = Some(map_.next_value()?);
                        }
                        GeneratedField::OneshotRunId => {
                            if oneshot_run_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("oneshotRunId"));
                            }
                            oneshot_run_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::AuthToken => {
                            if auth_token__.is_some() {
                                return Err(serde::de::Error::duplicate_field("authToken"));
                            }
                            auth_token__ = Some(map_.next_value()?);
                        }
                        GeneratedField::BuildCommit => {
                            if build_commit__.is_some() {
                                return Err(serde::de::Error::duplicate_field("buildCommit"));
                            }
                            build_commit__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(WorkerHello {
                    worker_id: worker_id__.unwrap_or_default(),
                    hostname: hostname__.unwrap_or_default(),
                    os: os__.unwrap_or_default(),
                    arch: arch__.unwrap_or_default(),
                    labels: labels__.unwrap_or_default(),
                    max_concurrency: max_concurrency__.unwrap_or_default(),
                    api_version: api_version__.unwrap_or_default(),
                    build_version: build_version__.unwrap_or_default(),
                    oneshot_run_id: oneshot_run_id__.unwrap_or_default(),
                    auth_token: auth_token__.unwrap_or_default(),
                    build_commit: build_commit__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.WorkerHello", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for WorkerNodeInfo {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.worker_id.is_empty() {
            len += 1;
        }
        if !self.hostname.is_empty() {
            len += 1;
        }
        if !self.os.is_empty() {
            len += 1;
        }
        if !self.arch.is_empty() {
            len += 1;
        }
        if !self.labels.is_empty() {
            len += 1;
        }
        if self.max_concurrency != 0 {
            len += 1;
        }
        if self.active_runs != 0 {
            len += 1;
        }
        if self.cpu_percent != 0. {
            len += 1;
        }
        if self.memory_bytes != 0 {
            len += 1;
        }
        if self.last_heartbeat_unix_ms != 0 {
            len += 1;
        }
        if self.online {
            len += 1;
        }
        if !self.connected_instance_id.is_empty() {
            len += 1;
        }
        if !self.version.is_empty() {
            len += 1;
        }
        if self.update_status.is_some() {
            len += 1;
        }
        if !self.build_commit.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.WorkerNodeInfo", len)?;
        if !self.worker_id.is_empty() {
            struct_ser.serialize_field("workerId", &self.worker_id)?;
        }
        if !self.hostname.is_empty() {
            struct_ser.serialize_field("hostname", &self.hostname)?;
        }
        if !self.os.is_empty() {
            struct_ser.serialize_field("os", &self.os)?;
        }
        if !self.arch.is_empty() {
            struct_ser.serialize_field("arch", &self.arch)?;
        }
        if !self.labels.is_empty() {
            struct_ser.serialize_field("labels", &self.labels)?;
        }
        if self.max_concurrency != 0 {
            struct_ser.serialize_field("maxConcurrency", &self.max_concurrency)?;
        }
        if self.active_runs != 0 {
            struct_ser.serialize_field("activeRuns", &self.active_runs)?;
        }
        if self.cpu_percent != 0. {
            struct_ser.serialize_field("cpuPercent", &self.cpu_percent)?;
        }
        if self.memory_bytes != 0 {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("memoryBytes", ToString::to_string(&self.memory_bytes).as_str())?;
        }
        if self.last_heartbeat_unix_ms != 0 {
            #[allow(clippy::needless_borrow)]
            #[allow(clippy::needless_borrows_for_generic_args)]
            struct_ser.serialize_field("lastHeartbeatUnixMs", ToString::to_string(&self.last_heartbeat_unix_ms).as_str())?;
        }
        if self.online {
            struct_ser.serialize_field("online", &self.online)?;
        }
        if !self.connected_instance_id.is_empty() {
            struct_ser.serialize_field("connectedInstanceId", &self.connected_instance_id)?;
        }
        if !self.version.is_empty() {
            struct_ser.serialize_field("version", &self.version)?;
        }
        if let Some(v) = self.update_status.as_ref() {
            struct_ser.serialize_field("updateStatus", v)?;
        }
        if !self.build_commit.is_empty() {
            struct_ser.serialize_field("buildCommit", &self.build_commit)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for WorkerNodeInfo {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "worker_id",
            "workerId",
            "hostname",
            "os",
            "arch",
            "labels",
            "max_concurrency",
            "maxConcurrency",
            "active_runs",
            "activeRuns",
            "cpu_percent",
            "cpuPercent",
            "memory_bytes",
            "memoryBytes",
            "last_heartbeat_unix_ms",
            "lastHeartbeatUnixMs",
            "online",
            "connected_instance_id",
            "connectedInstanceId",
            "version",
            "update_status",
            "updateStatus",
            "build_commit",
            "buildCommit",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            WorkerId,
            Hostname,
            Os,
            Arch,
            Labels,
            MaxConcurrency,
            ActiveRuns,
            CpuPercent,
            MemoryBytes,
            LastHeartbeatUnixMs,
            Online,
            ConnectedInstanceId,
            Version,
            UpdateStatus,
            BuildCommit,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "workerId" | "worker_id" => Ok(GeneratedField::WorkerId),
                            "hostname" => Ok(GeneratedField::Hostname),
                            "os" => Ok(GeneratedField::Os),
                            "arch" => Ok(GeneratedField::Arch),
                            "labels" => Ok(GeneratedField::Labels),
                            "maxConcurrency" | "max_concurrency" => Ok(GeneratedField::MaxConcurrency),
                            "activeRuns" | "active_runs" => Ok(GeneratedField::ActiveRuns),
                            "cpuPercent" | "cpu_percent" => Ok(GeneratedField::CpuPercent),
                            "memoryBytes" | "memory_bytes" => Ok(GeneratedField::MemoryBytes),
                            "lastHeartbeatUnixMs" | "last_heartbeat_unix_ms" => Ok(GeneratedField::LastHeartbeatUnixMs),
                            "online" => Ok(GeneratedField::Online),
                            "connectedInstanceId" | "connected_instance_id" => Ok(GeneratedField::ConnectedInstanceId),
                            "version" => Ok(GeneratedField::Version),
                            "updateStatus" | "update_status" => Ok(GeneratedField::UpdateStatus),
                            "buildCommit" | "build_commit" => Ok(GeneratedField::BuildCommit),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = WorkerNodeInfo;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.WorkerNodeInfo")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<WorkerNodeInfo, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut worker_id__ = None;
                let mut hostname__ = None;
                let mut os__ = None;
                let mut arch__ = None;
                let mut labels__ = None;
                let mut max_concurrency__ = None;
                let mut active_runs__ = None;
                let mut cpu_percent__ = None;
                let mut memory_bytes__ = None;
                let mut last_heartbeat_unix_ms__ = None;
                let mut online__ = None;
                let mut connected_instance_id__ = None;
                let mut version__ = None;
                let mut update_status__ = None;
                let mut build_commit__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::WorkerId => {
                            if worker_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("workerId"));
                            }
                            worker_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Hostname => {
                            if hostname__.is_some() {
                                return Err(serde::de::Error::duplicate_field("hostname"));
                            }
                            hostname__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Os => {
                            if os__.is_some() {
                                return Err(serde::de::Error::duplicate_field("os"));
                            }
                            os__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Arch => {
                            if arch__.is_some() {
                                return Err(serde::de::Error::duplicate_field("arch"));
                            }
                            arch__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Labels => {
                            if labels__.is_some() {
                                return Err(serde::de::Error::duplicate_field("labels"));
                            }
                            labels__ = Some(
                                map_.next_value::<std::collections::HashMap<_, _>>()?
                            );
                        }
                        GeneratedField::MaxConcurrency => {
                            if max_concurrency__.is_some() {
                                return Err(serde::de::Error::duplicate_field("maxConcurrency"));
                            }
                            max_concurrency__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::ActiveRuns => {
                            if active_runs__.is_some() {
                                return Err(serde::de::Error::duplicate_field("activeRuns"));
                            }
                            active_runs__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::CpuPercent => {
                            if cpu_percent__.is_some() {
                                return Err(serde::de::Error::duplicate_field("cpuPercent"));
                            }
                            cpu_percent__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::MemoryBytes => {
                            if memory_bytes__.is_some() {
                                return Err(serde::de::Error::duplicate_field("memoryBytes"));
                            }
                            memory_bytes__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::LastHeartbeatUnixMs => {
                            if last_heartbeat_unix_ms__.is_some() {
                                return Err(serde::de::Error::duplicate_field("lastHeartbeatUnixMs"));
                            }
                            last_heartbeat_unix_ms__ = 
                                Some(map_.next_value::<::pbjson::private::NumberDeserialize<_>>()?.0)
                            ;
                        }
                        GeneratedField::Online => {
                            if online__.is_some() {
                                return Err(serde::de::Error::duplicate_field("online"));
                            }
                            online__ = Some(map_.next_value()?);
                        }
                        GeneratedField::ConnectedInstanceId => {
                            if connected_instance_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("connectedInstanceId"));
                            }
                            connected_instance_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Version => {
                            if version__.is_some() {
                                return Err(serde::de::Error::duplicate_field("version"));
                            }
                            version__ = Some(map_.next_value()?);
                        }
                        GeneratedField::UpdateStatus => {
                            if update_status__.is_some() {
                                return Err(serde::de::Error::duplicate_field("updateStatus"));
                            }
                            update_status__ = map_.next_value()?;
                        }
                        GeneratedField::BuildCommit => {
                            if build_commit__.is_some() {
                                return Err(serde::de::Error::duplicate_field("buildCommit"));
                            }
                            build_commit__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(WorkerNodeInfo {
                    worker_id: worker_id__.unwrap_or_default(),
                    hostname: hostname__.unwrap_or_default(),
                    os: os__.unwrap_or_default(),
                    arch: arch__.unwrap_or_default(),
                    labels: labels__.unwrap_or_default(),
                    max_concurrency: max_concurrency__.unwrap_or_default(),
                    active_runs: active_runs__.unwrap_or_default(),
                    cpu_percent: cpu_percent__.unwrap_or_default(),
                    memory_bytes: memory_bytes__.unwrap_or_default(),
                    last_heartbeat_unix_ms: last_heartbeat_unix_ms__.unwrap_or_default(),
                    online: online__.unwrap_or_default(),
                    connected_instance_id: connected_instance_id__.unwrap_or_default(),
                    version: version__.unwrap_or_default(),
                    update_status: update_status__,
                    build_commit: build_commit__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.WorkerNodeInfo", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for WorkerToControlFrame {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.frame.is_some() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.WorkerToControlFrame", len)?;
        if let Some(v) = self.frame.as_ref() {
            match v {
                worker_to_control_frame::Frame::Hello(v) => {
                    struct_ser.serialize_field("hello", v)?;
                }
                worker_to_control_frame::Frame::Heartbeat(v) => {
                    struct_ser.serialize_field("heartbeat", v)?;
                }
                worker_to_control_frame::Frame::RunEvent(v) => {
                    struct_ser.serialize_field("runEvent", v)?;
                }
                worker_to_control_frame::Frame::RunCommit(v) => {
                    struct_ser.serialize_field("runCommit", v)?;
                }
                worker_to_control_frame::Frame::AckControlSeq(v) => {
                    #[allow(clippy::needless_borrow)]
                    #[allow(clippy::needless_borrows_for_generic_args)]
                    struct_ser.serialize_field("ackControlSeq", ToString::to_string(&v).as_str())?;
                }
                worker_to_control_frame::Frame::UpdateReport(v) => {
                    struct_ser.serialize_field("updateReport", v)?;
                }
            }
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for WorkerToControlFrame {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "hello",
            "heartbeat",
            "run_event",
            "runEvent",
            "run_commit",
            "runCommit",
            "ack_control_seq",
            "ackControlSeq",
            "update_report",
            "updateReport",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Hello,
            Heartbeat,
            RunEvent,
            RunCommit,
            AckControlSeq,
            UpdateReport,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "hello" => Ok(GeneratedField::Hello),
                            "heartbeat" => Ok(GeneratedField::Heartbeat),
                            "runEvent" | "run_event" => Ok(GeneratedField::RunEvent),
                            "runCommit" | "run_commit" => Ok(GeneratedField::RunCommit),
                            "ackControlSeq" | "ack_control_seq" => Ok(GeneratedField::AckControlSeq),
                            "updateReport" | "update_report" => Ok(GeneratedField::UpdateReport),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = WorkerToControlFrame;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.WorkerToControlFrame")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<WorkerToControlFrame, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut frame__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Hello => {
                            if frame__.is_some() {
                                return Err(serde::de::Error::duplicate_field("hello"));
                            }
                            frame__ = map_.next_value::<::std::option::Option<_>>()?.map(worker_to_control_frame::Frame::Hello)
;
                        }
                        GeneratedField::Heartbeat => {
                            if frame__.is_some() {
                                return Err(serde::de::Error::duplicate_field("heartbeat"));
                            }
                            frame__ = map_.next_value::<::std::option::Option<_>>()?.map(worker_to_control_frame::Frame::Heartbeat)
;
                        }
                        GeneratedField::RunEvent => {
                            if frame__.is_some() {
                                return Err(serde::de::Error::duplicate_field("runEvent"));
                            }
                            frame__ = map_.next_value::<::std::option::Option<_>>()?.map(worker_to_control_frame::Frame::RunEvent)
;
                        }
                        GeneratedField::RunCommit => {
                            if frame__.is_some() {
                                return Err(serde::de::Error::duplicate_field("runCommit"));
                            }
                            frame__ = map_.next_value::<::std::option::Option<_>>()?.map(worker_to_control_frame::Frame::RunCommit)
;
                        }
                        GeneratedField::AckControlSeq => {
                            if frame__.is_some() {
                                return Err(serde::de::Error::duplicate_field("ackControlSeq"));
                            }
                            frame__ = map_.next_value::<::std::option::Option<::pbjson::private::NumberDeserialize<_>>>()?.map(|x| worker_to_control_frame::Frame::AckControlSeq(x.0));
                        }
                        GeneratedField::UpdateReport => {
                            if frame__.is_some() {
                                return Err(serde::de::Error::duplicate_field("updateReport"));
                            }
                            frame__ = map_.next_value::<::std::option::Option<_>>()?.map(worker_to_control_frame::Frame::UpdateReport)
;
                        }
                    }
                }
                Ok(WorkerToControlFrame {
                    frame: frame__,
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.WorkerToControlFrame", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for WorkerUpdateCommand {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.target_version.is_empty() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.WorkerUpdateCommand", len)?;
        if !self.target_version.is_empty() {
            struct_ser.serialize_field("targetVersion", &self.target_version)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for WorkerUpdateCommand {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "target_version",
            "targetVersion",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            TargetVersion,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "targetVersion" | "target_version" => Ok(GeneratedField::TargetVersion),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = WorkerUpdateCommand;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.WorkerUpdateCommand")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<WorkerUpdateCommand, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut target_version__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::TargetVersion => {
                            if target_version__.is_some() {
                                return Err(serde::de::Error::duplicate_field("targetVersion"));
                            }
                            target_version__ = Some(map_.next_value()?);
                        }
                    }
                }
                Ok(WorkerUpdateCommand {
                    target_version: target_version__.unwrap_or_default(),
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.WorkerUpdateCommand", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for WorkerUpdateEntry {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.worker_id.is_empty() {
            len += 1;
        }
        if !self.hostname.is_empty() {
            len += 1;
        }
        if !self.os.is_empty() {
            len += 1;
        }
        if !self.arch.is_empty() {
            len += 1;
        }
        if !self.platform.is_empty() {
            len += 1;
        }
        if self.online {
            len += 1;
        }
        if !self.current_version.is_empty() {
            len += 1;
        }
        if self.status.is_some() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.WorkerUpdateEntry", len)?;
        if !self.worker_id.is_empty() {
            struct_ser.serialize_field("workerId", &self.worker_id)?;
        }
        if !self.hostname.is_empty() {
            struct_ser.serialize_field("hostname", &self.hostname)?;
        }
        if !self.os.is_empty() {
            struct_ser.serialize_field("os", &self.os)?;
        }
        if !self.arch.is_empty() {
            struct_ser.serialize_field("arch", &self.arch)?;
        }
        if !self.platform.is_empty() {
            struct_ser.serialize_field("platform", &self.platform)?;
        }
        if self.online {
            struct_ser.serialize_field("online", &self.online)?;
        }
        if !self.current_version.is_empty() {
            struct_ser.serialize_field("currentVersion", &self.current_version)?;
        }
        if let Some(v) = self.status.as_ref() {
            struct_ser.serialize_field("status", v)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for WorkerUpdateEntry {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "worker_id",
            "workerId",
            "hostname",
            "os",
            "arch",
            "platform",
            "online",
            "current_version",
            "currentVersion",
            "status",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            WorkerId,
            Hostname,
            Os,
            Arch,
            Platform,
            Online,
            CurrentVersion,
            Status,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "workerId" | "worker_id" => Ok(GeneratedField::WorkerId),
                            "hostname" => Ok(GeneratedField::Hostname),
                            "os" => Ok(GeneratedField::Os),
                            "arch" => Ok(GeneratedField::Arch),
                            "platform" => Ok(GeneratedField::Platform),
                            "online" => Ok(GeneratedField::Online),
                            "currentVersion" | "current_version" => Ok(GeneratedField::CurrentVersion),
                            "status" => Ok(GeneratedField::Status),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = WorkerUpdateEntry;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.WorkerUpdateEntry")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<WorkerUpdateEntry, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut worker_id__ = None;
                let mut hostname__ = None;
                let mut os__ = None;
                let mut arch__ = None;
                let mut platform__ = None;
                let mut online__ = None;
                let mut current_version__ = None;
                let mut status__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::WorkerId => {
                            if worker_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("workerId"));
                            }
                            worker_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Hostname => {
                            if hostname__.is_some() {
                                return Err(serde::de::Error::duplicate_field("hostname"));
                            }
                            hostname__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Os => {
                            if os__.is_some() {
                                return Err(serde::de::Error::duplicate_field("os"));
                            }
                            os__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Arch => {
                            if arch__.is_some() {
                                return Err(serde::de::Error::duplicate_field("arch"));
                            }
                            arch__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Platform => {
                            if platform__.is_some() {
                                return Err(serde::de::Error::duplicate_field("platform"));
                            }
                            platform__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Online => {
                            if online__.is_some() {
                                return Err(serde::de::Error::duplicate_field("online"));
                            }
                            online__ = Some(map_.next_value()?);
                        }
                        GeneratedField::CurrentVersion => {
                            if current_version__.is_some() {
                                return Err(serde::de::Error::duplicate_field("currentVersion"));
                            }
                            current_version__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Status => {
                            if status__.is_some() {
                                return Err(serde::de::Error::duplicate_field("status"));
                            }
                            status__ = map_.next_value()?;
                        }
                    }
                }
                Ok(WorkerUpdateEntry {
                    worker_id: worker_id__.unwrap_or_default(),
                    hostname: hostname__.unwrap_or_default(),
                    os: os__.unwrap_or_default(),
                    arch: arch__.unwrap_or_default(),
                    platform: platform__.unwrap_or_default(),
                    online: online__.unwrap_or_default(),
                    current_version: current_version__.unwrap_or_default(),
                    status: status__,
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.WorkerUpdateEntry", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for WorkerUpdateReport {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if !self.worker_id.is_empty() {
            len += 1;
        }
        if self.status.is_some() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.WorkerUpdateReport", len)?;
        if !self.worker_id.is_empty() {
            struct_ser.serialize_field("workerId", &self.worker_id)?;
        }
        if let Some(v) = self.status.as_ref() {
            struct_ser.serialize_field("status", v)?;
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for WorkerUpdateReport {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "worker_id",
            "workerId",
            "status",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            WorkerId,
            Status,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "workerId" | "worker_id" => Ok(GeneratedField::WorkerId),
                            "status" => Ok(GeneratedField::Status),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = WorkerUpdateReport;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.WorkerUpdateReport")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<WorkerUpdateReport, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut worker_id__ = None;
                let mut status__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::WorkerId => {
                            if worker_id__.is_some() {
                                return Err(serde::de::Error::duplicate_field("workerId"));
                            }
                            worker_id__ = Some(map_.next_value()?);
                        }
                        GeneratedField::Status => {
                            if status__.is_some() {
                                return Err(serde::de::Error::duplicate_field("status"));
                            }
                            status__ = map_.next_value()?;
                        }
                    }
                }
                Ok(WorkerUpdateReport {
                    worker_id: worker_id__.unwrap_or_default(),
                    status: status__,
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.WorkerUpdateReport", FIELDS, GeneratedVisitor)
    }
}
impl serde::Serialize for WorkspaceSource {
    #[allow(deprecated)]
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut len = 0;
        if self.kind.is_some() {
            len += 1;
        }
        let mut struct_ser = serializer.serialize_struct("harness.v1.WorkspaceSource", len)?;
        if let Some(v) = self.kind.as_ref() {
            match v {
                workspace_source::Kind::Git(v) => {
                    struct_ser.serialize_field("git", v)?;
                }
                workspace_source::Kind::EmptyScratch(v) => {
                    struct_ser.serialize_field("emptyScratch", v)?;
                }
            }
        }
        struct_ser.end()
    }
}
impl<'de> serde::Deserialize<'de> for WorkspaceSource {
    #[allow(deprecated)]
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const FIELDS: &[&str] = &[
            "git",
            "empty_scratch",
            "emptyScratch",
        ];

        #[allow(clippy::enum_variant_names)]
        enum GeneratedField {
            Git,
            EmptyScratch,
        }
        impl<'de> serde::Deserialize<'de> for GeneratedField {
            fn deserialize<D>(deserializer: D) -> std::result::Result<GeneratedField, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                struct GeneratedVisitor;

                impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
                    type Value = GeneratedField;

                    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        write!(formatter, "expected one of: {:?}", &FIELDS)
                    }

                    #[allow(unused_variables)]
                    fn visit_str<E>(self, value: &str) -> std::result::Result<GeneratedField, E>
                    where
                        E: serde::de::Error,
                    {
                        match value {
                            "git" => Ok(GeneratedField::Git),
                            "emptyScratch" | "empty_scratch" => Ok(GeneratedField::EmptyScratch),
                            _ => Err(serde::de::Error::unknown_field(value, FIELDS)),
                        }
                    }
                }
                deserializer.deserialize_identifier(GeneratedVisitor)
            }
        }
        struct GeneratedVisitor;
        impl<'de> serde::de::Visitor<'de> for GeneratedVisitor {
            type Value = WorkspaceSource;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("struct harness.v1.WorkspaceSource")
            }

            fn visit_map<V>(self, mut map_: V) -> std::result::Result<WorkspaceSource, V::Error>
                where
                    V: serde::de::MapAccess<'de>,
            {
                let mut kind__ = None;
                while let Some(k) = map_.next_key()? {
                    match k {
                        GeneratedField::Git => {
                            if kind__.is_some() {
                                return Err(serde::de::Error::duplicate_field("git"));
                            }
                            kind__ = map_.next_value::<::std::option::Option<_>>()?.map(workspace_source::Kind::Git)
;
                        }
                        GeneratedField::EmptyScratch => {
                            if kind__.is_some() {
                                return Err(serde::de::Error::duplicate_field("emptyScratch"));
                            }
                            kind__ = map_.next_value::<::std::option::Option<_>>()?.map(workspace_source::Kind::EmptyScratch);
                        }
                    }
                }
                Ok(WorkspaceSource {
                    kind: kind__,
                })
            }
        }
        deserializer.deserialize_struct("harness.v1.WorkspaceSource", FIELDS, GeneratedVisitor)
    }
}
