//! The discovery files for agents and the API reference. Ported from `AgentDocsTest` and
//! `ApiDocsAccessTest` (php-final). `llms.txt` and `skill.md` must be the text that the PHP app
//! rendered for the same URL. The command lines in them use the `Mothtrap <command>` form.

mod docs_support;

use std::collections::BTreeSet;

use app::models::{Organization, OrganizationUser, Role, User};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!("{}/tests/fixtures/mcp/{name}", env!("CARGO_MANIFEST_DIR")))
        .expect("the fixture exists")
}

#[laravel::test]
async fn llms_txt_is_the_text_of_the_fixture(app: Application) {
    let response = app.get("/llms.txt").await;

    response
        .assert_ok()
        .assert_header("content-type", "text/plain; charset=UTF-8");
    assert_eq!(response.text(), fixture("golden-llms.txt"));
}

#[laravel::test]
async fn llms_txt_lists_every_tool_every_ability_and_the_install_line(app: Application) {
    let text = app.get("/llms.txt").await.text();

    assert!(text.starts_with("# Mothtrap"));

    for server in [app::mcp::ServerKind::Product, app::mcp::ServerKind::Admin] {
        for tool in server.definitions() {
            let name = tool["name"].as_str().unwrap_or_default();
            assert!(text.contains(&format!("`{name}`")), "{name}");
        }
    }

    for ability in app::services::api_tokens::PRODUCT.iter().chain([&"instance_admin"]) {
        assert!(text.contains(&format!("`{ability}`")), "{ability}");
    }

    for line in [
        "install --name=\"Your Name\" --email=you@example.com --with-token=agent --json",
        "http://localhost/mcp",
        "mcp:start mothtrap-admin",
        "http://localhost/skill.md",
        "http://localhost/settings/tokens",
        "[API reference](http://localhost/docs/api)",
        "Only an owner can get it, it must be the only ability of the token, and it expires in 7 days or less.",
        "Each call adds a new comment.",
    ] {
        assert!(text.contains(line), "{line}");
    }
}

#[laravel::test]
async fn llms_txt_lists_only_commands_that_exist(app: Application) {
    let listed = app.command("list").await;

    for (name, _) in app::services::agent_docs::COMMANDS {
        listed.assert_output_contains(name);
    }
}

#[laravel::test]
async fn skill_md_is_an_agent_skill_with_the_server_workflow(app: Application) {
    let response = app.get("/skill.md").await;

    response
        .assert_ok()
        .assert_header("content-type", "text/markdown; charset=UTF-8");

    let text = response.text();
    assert_eq!(text, fixture("golden-skill.md"));
    assert!(text.starts_with("---\nname: mothtrap\ndescription: "));
    assert!(text.contains(app::mcp::ServerKind::Product.instructions()));
    assert!(text.contains("claude mcp add --transport http mothtrap http://localhost/mcp"));
}

#[laravel::test]
async fn llms_txt_and_skill_md_have_a_server_part_and_a_client_part(app: Application) {
    use app::services::agent_docs::{CLIENT_COMMANDS, CLIENT_DEPLOY};

    for path in ["/llms.txt", "/skill.md"] {
        let text = app.get(path).await.text();
        let (client, server) = docs_support::both_parts(&text, "");

        assert!(
            server.contains("docker exec mothtrap mothtrap <command>"),
            "{path}: {server}"
        );
        assert!(
            client.contains("export MOTHTRAP_URL=http://localhost\n"),
            "{path}: {client}"
        );
        assert!(client.contains("export MOTHTRAP_TOKEN=<token>\n"), "{path}: {client}");
        docs_support::assert_client_install(client, path);
        docs_support::assert_released(&text, path);

        // Each command is in the CLI now, so no command stands under a planned line.
        assert!(!client.contains("Planned"), "{path}: {client}");
        for (command, _) in CLIENT_COMMANDS {
            assert!(client.contains(&format!("- `{command}`: ")), "{path}: {command}");
        }
        for command in [
            "`mothtrap auth login --url <url>`",
            "`mothtrap auth login --with-token`",
            "`mothtrap auth status`",
            "`mothtrap doctor`",
            "`mothtrap deploys new --release <version> --env <environment>`",
            "`mothtrap skills install`",
            "`mothtrap mcp connect --client claude`",
        ] {
            assert!(client.contains(command), "{path}: {command}");
        }
        assert!(client.contains("Read the token from stdin"), "{path}");

        // The deploy route of the REST API shows the CLI command next to it.
        assert!(text.contains(CLIENT_DEPLOY), "{path}");

        assert_eq!(
            docs_support::bare_server_commands(client),
            Vec::<String>::new(),
            "{path}"
        );
    }
}

#[laravel::test]
async fn the_agent_docs_and_the_mcp_texts_name_one_token_variable(app: Application) {
    let llms = app.get("/llms.txt").await.text();
    let skill = app.get("/skill.md").await.text();
    let instructions = app::mcp::ServerKind::Product.instructions();

    for (doc, text) in [
        ("llms.txt", llms.as_str()),
        ("skill.md", skill.as_str()),
        ("product instructions", instructions),
    ] {
        docs_support::assert_one_token_env(text, doc);
        assert!(text.contains("MOTHTRAP_TOKEN"), "{doc}");
    }

    for client in app::services::mcp_connect::CLIENTS {
        let argument = format!("--client={client}");
        for arguments in [
            vec!["mcp:connect", argument.as_str()],
            vec!["mcp:connect", argument.as_str(), "--json"],
        ] {
            let result = app.command_args(arguments).await;
            result.assert_successful();
            docs_support::assert_one_token_env(result.output(), client);
        }
    }
}

#[test]
fn the_product_instructions_name_the_client_cli_and_the_container() {
    let instructions = app::mcp::ServerKind::Product.instructions();

    assert!(instructions.contains("client CLI"));
    assert!(instructions.contains(app::services::agent_docs::CLIENT_REPOSITORY));
    assert!(instructions.contains(app::services::agent_docs::CLIENT_INSTALL_SHELL));
    assert!(instructions.contains("Mothtrap v0.7.0 or later"));
    assert!(instructions.contains("need Mothtrap v0.8.0 or later"));
    docs_support::assert_released(instructions, "product instructions");

    // The order: the install, then the device login, then the login with --with-token, then
    // skills install.
    let install = instructions.find(app::services::agent_docs::CLIENT_INSTALL_SHELL);
    let device = instructions.find("`mothtrap auth login --url <url>`");
    let token = instructions.find("`echo \"$MOTHTRAP_TOKEN\" | mothtrap auth login --url <url> --with-token`");
    let skills = instructions.find("`mothtrap skills install`");
    assert!(
        install.is_some() && install < device && device < token && token < skills,
        "{instructions}"
    );
    assert!(instructions.contains("docker exec mothtrap mothtrap token:create"));
    assert_eq!(docs_support::bare_server_commands(instructions), Vec::<String>::new());
}

#[test]
fn the_list_deploys_tool_names_the_rest_route_and_the_ingest_item() {
    let tool = app::mcp::ServerKind::Product
        .definitions()
        .iter()
        .find(|tool| tool["name"] == "list-deploys")
        .expect("the tool exists");
    let description = tool["description"].as_str().unwrap_or_default();

    assert!(
        description.contains("POST /api/v1/projects/<project id>/releases/<version>/deploys"),
        "{description}"
    );
    assert!(description.contains("releases:write"), "{description}");
    assert!(description.contains("server key"), "{description}");
}

#[test]
fn the_check_finds_a_server_command_with_no_docker_exec() {
    assert_eq!(
        docs_support::bare_server_commands("Run mothtrap token:create, then mothtrap status."),
        ["mothtrap token:create", "mothtrap status"]
    );
    for text in [
        "docker exec mothtrap mothtrap token:create --json",
        "mothtrap issues list, mothtrap doctor and mothtrap skills install",
    ] {
        assert_eq!(docs_support::bare_server_commands(text), Vec::<String>::new(), "{text}");
    }
    assert_eq!(
        docs_support::token_env_names("$MOTHTRAP_API_TOKEN, MOTHTRAP_TOKEN and MOTHTRAP_URL"),
        BTreeSet::from(["MOTHTRAP_API_TOKEN".to_owned(), "MOTHTRAP_TOKEN".to_owned()])
    );
}

#[laravel::test]
async fn a_guest_an_owner_and_a_member_can_read_the_api_reference(app: Application) -> laravel::Result<()> {
    let organization = create!(Organization {
        name: "Acme",
        slug: "acme"
    })
    .await?;
    let owner = User::factory().create().await?;
    let member = User::factory().create().await?;

    for (user, role) in [(&owner, Role::Owner), (&member, Role::Member)] {
        create!(OrganizationUser {
            organization_id: organization.id,
            user_id: user.id,
            role,
        })
        .await?;
    }

    for url in [
        "/docs/api",
        "/docs/api.json",
        "/docs/ingest-v1.json",
        "/docs/postman.json",
    ] {
        app.get(url).await.assert_ok();
        app.get(url).acting_as(&owner).await.assert_ok();
        app.get(url).acting_as(&member).await.assert_ok();
    }

    Ok(())
}

#[laravel::test]
async fn the_openapi_document_is_the_committed_file_with_the_url_of_this_instance(app: Application) {
    let mut document: Value = app.get("/docs/api.json").await.assert_ok().json();

    assert_eq!(document["servers"][0]["url"], "http://localhost/api/v1");
    document["servers"] = committed("docs/api/openapi.json")["servers"].clone();
    assert_eq!(document, committed("docs/api/openapi.json"));
    assert!(read("docs/api/openapi.yaml").contains("Each request adds a new comment."));
}

#[test]
fn each_json_copy_is_the_same_document_as_its_yaml_file() {
    // The YAML files are the source. Change both files, or the JSON copy is out of date.
    for name in ["openapi", "ingest-v1.openapi"] {
        let from_yaml = numbers_as_floats(yaml::parse(&read(&format!("docs/api/{name}.yaml"))));
        let from_json = numbers_as_floats(committed(&format!("docs/api/{name}.json")));

        assert_eq!(from_yaml, from_json, "docs/api/{name}.json is not docs/api/{name}.yaml");
    }
}

#[test]
fn the_yaml_reader_reads_the_forms_of_the_openapi_files() {
    let text = "a: 1\nb: 'it''s'\nc: {  }\nd: []\ne:\n  -\n    f: true\n  - g\n'200':\n  h: |-\n    one\n\n    two\n  i: null\n  j: 2.5\n";

    assert_eq!(
        yaml::parse(text),
        json!({
            "a": 1,
            "b": "it's",
            "c": {},
            "d": [],
            "e": [{ "f": true }, "g"],
            "200": { "h": "one\n\ntwo", "i": null, "j": 2.5 }
        })
    );
}

#[laravel::test]
async fn the_ingest_document_has_the_url_of_this_instance_and_the_batch_schema(app: Application) {
    let response = app.get("/docs/ingest-v1.json").await;
    response.assert_ok().assert_header("content-type", "application/json");
    let document: Value = response.json();

    assert_eq!(document["servers"][0]["url"], "http://localhost/api/ingest/v1");

    // Each schema of the committed document stays, and each definition of the batch schema is a
    // schema next to it, so no name of the two files can be the same.
    let committed = committed("docs/api/ingest-v1.openapi.json");
    let definitions = committed_schema()["$defs"].as_object().expect("$defs").clone();
    let schemas = document["components"]["schemas"].as_object().expect("schemas");
    for (name, schema) in committed["components"]["schemas"].as_object().expect("schemas") {
        assert!(!definitions.contains_key(name), "{name} is a schema and a definition");
        assert_eq!(&schemas[name], schema, "{name}");
    }
    assert_eq!(
        schemas.len(),
        committed["components"]["schemas"]
            .as_object()
            .map_or(0, serde_json::Map::len)
            + definitions.len()
            + 1
    );
    assert_eq!(schemas["Batch"]["required"], json!(["sent_at", "sdk", "items"]));
    assert!(schemas["Batch"].get("$id").is_none());

    // Each `$ref` points into the document.
    let mut references = Vec::new();
    references_in(&document, &mut references);
    assert!(references.contains(&"#/components/schemas/Batch".to_owned()));
    for reference in references {
        let pointer = reference
            .strip_prefix('#')
            .unwrap_or_else(|| panic!("{reference} is not local"));
        assert!(document.pointer(pointer).is_some(), "{reference} points to nothing");
    }
}

#[test]
fn the_ingest_document_names_each_header_that_a_browser_can_read() {
    let document = committed("docs/api/ingest-v1.openapi.json");
    let headers: BTreeSet<String> = document["components"]["headers"]
        .as_object()
        .expect("headers")
        .keys()
        .map(|name| name.to_lowercase())
        .collect();

    // `deprecation` and `sunset` are for the legacy routes. The v1 route does not send them.
    for name in app::ingest::http::cors::V1_EXPOSE_HEADERS.split(", ") {
        if !["deprecation", "sunset"].contains(&name) {
            assert!(
                headers.contains(name),
                "docs/api/ingest-v1.openapi.yaml has no header {name}"
            );
        }
    }

    let expose = document["components"]["headers"]["Access-Control-Expose-Headers"]["description"]
        .as_str()
        .unwrap_or_default();
    assert!(expose.contains(app::ingest::http::cors::V1_EXPOSE_HEADERS), "{expose}");
}

#[laravel::test]
async fn the_postman_collection_has_the_url_of_this_instance_and_each_operation(app: Application) {
    let response = app.get("/docs/postman.json").await;
    response.assert_ok().assert_header("content-type", "application/json");
    let collection: Value = response.json();

    assert_eq!(
        collection["info"]["schema"],
        "https://schema.getpostman.com/json/collection/v2.1.0/collection.json"
    );
    let variables: Vec<(&str, &str)> = collection["variable"]
        .as_array()
        .expect("variables")
        .iter()
        .map(|variable| {
            (
                variable["key"].as_str().unwrap_or_default(),
                variable["value"].as_str().unwrap_or_default(),
            )
        })
        .collect();
    assert_eq!(
        variables,
        [
            ("baseUrl", "http://localhost"),
            ("apiToken", ""),
            ("serverKey", ""),
            ("browserKey", "")
        ]
    );

    // `npm run docs:postman` makes the collection. The method and the path of each request must
    // be an operation of the OpenAPI files, and each operation must have a request.
    let mut expected = operations(&committed("docs/api/openapi.json"), "/api/v1");
    expected.extend(operations(
        &committed("docs/api/ingest-v1.openapi.json"),
        "/api/ingest/v1",
    ));
    let mut found = BTreeSet::new();
    requests_in(&collection, &mut found);

    assert_eq!(found, expected, "run npm run docs:postman");
}

fn read(path: &str) -> String {
    std::fs::read_to_string(format!("{}/{path}", env!("CARGO_MANIFEST_DIR"))).expect("the file exists")
}

fn committed(path: &str) -> Value {
    serde_json::from_str(&read(path)).expect("the file is JSON")
}

fn committed_schema() -> Value {
    committed("docs/ingest-v1.schema.json")
}

/// YAML `200.0` is JSON `200`. The comparison of the two files reads each number as a float.
fn numbers_as_floats(value: Value) -> Value {
    match value {
        Value::Number(number) => json!(number.as_f64().expect("a number")),
        Value::Array(items) => Value::Array(items.into_iter().map(numbers_as_floats).collect()),
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(key, value)| (key, numbers_as_floats(value)))
                .collect(),
        ),
        other => other,
    }
}

fn references_in(node: &Value, found: &mut Vec<String>) {
    match node {
        Value::Object(map) => {
            if let Some(Value::String(reference)) = map.get("$ref") {
                found.push(reference.clone());
            }
            map.values().for_each(|value| references_in(value, found));
        }
        Value::Array(items) => items.iter().for_each(|value| references_in(value, found)),
        _ => {}
    }
}

/// `GET /api/v1/projects/{project}` for each operation of a document.
fn operations(document: &Value, prefix: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for (path, item) in document["paths"].as_object().expect("paths") {
        for method in item
            .as_object()
            .expect("path item")
            .keys()
            .filter(|key| *key != "parameters")
        {
            found.insert(format!("{} {prefix}{path}", method.to_uppercase()));
        }
    }
    found
}

/// The method and the path of each request of a collection. `:project` is `{project}`.
fn requests_in(item: &Value, found: &mut BTreeSet<String>) {
    if let Some(request) = item.get("request") {
        let path: Vec<String> = request["url"]["path"]
            .as_array()
            .expect("url.path")
            .iter()
            .map(|part| {
                let part = part.as_str().unwrap_or_default();
                part.strip_prefix(':')
                    .map_or_else(|| part.to_owned(), |name| format!("{{{name}}}"))
            })
            .collect();
        found.insert(format!(
            "{} /{}",
            request["method"].as_str().unwrap_or_default(),
            path.join("/")
        ));
    }
    for child in item["item"].as_array().into_iter().flatten() {
        requests_in(child, found);
    }
}

#[laravel::test]
async fn each_link_in_llms_txt_and_skill_md_opens(app: Application) {
    let text = format!(
        "{}{}",
        app.get("/llms.txt").await.text(),
        app.get("/skill.md").await.text()
    );
    let links: Vec<&str> = text
        .split("](")
        .skip(1)
        .filter_map(|rest| rest.split(')').next())
        .filter(|link| link.starts_with("http"))
        .collect();

    for link in [
        "http://localhost/docs/api",
        "http://localhost/docs/api.json",
        "http://localhost/docs/ingest-v1.json",
        "http://localhost/docs/postman.json",
    ] {
        assert!(links.contains(&link), "{link}");
    }

    for link in links {
        let path = link.trim_start_matches("http://localhost");
        app.get(path).await.assert_ok();
    }
}

/// A reader for the YAML of the `OpenAPI` files: block maps, block lists, plain and single-quoted
/// scalars, `|` and `|-` blocks, `{  }` and `[]`. It is not a full YAML parser. The files use no
/// other form.
mod yaml {
    use serde_json::{Map, Value, json};

    pub fn parse(text: &str) -> Value {
        let mut reader = Reader {
            lines: text.lines().collect(),
            at: 0,
        };
        let value = reader.node(0);
        reader.skip_blank();
        assert_eq!(reader.at, reader.lines.len(), "line {} is not read", reader.at + 1);
        value
    }

    struct Reader<'a> {
        lines: Vec<&'a str>,
        at: usize,
    }

    fn indent(line: &str) -> usize {
        line.len() - line.trim_start_matches(' ').len()
    }

    fn is_item(rest: &str) -> bool {
        rest == "-" || rest.starts_with("- ")
    }

    impl Reader<'_> {
        fn skip_blank(&mut self) {
            while self.at < self.lines.len() && self.lines[self.at].trim().is_empty() {
                self.at += 1;
            }
        }

        /// The indent of the next line that is not blank, or 0 at the end.
        fn next_indent(&mut self) -> usize {
            self.skip_blank();
            self.lines.get(self.at).map_or(0, |line| indent(line))
        }

        fn node(&mut self, at_indent: usize) -> Value {
            self.skip_blank();
            if is_item(&self.lines[self.at][at_indent..]) {
                self.list(at_indent)
            } else {
                self.map(at_indent)
            }
        }

        fn list(&mut self, at_indent: usize) -> Value {
            let mut items = Vec::new();
            while self.at < self.lines.len() && self.next_indent() == at_indent {
                let rest = &self.lines[self.at][at_indent..];
                if !is_item(rest) {
                    break;
                }
                self.at += 1;
                if rest == "-" {
                    let child = self.next_indent();
                    assert!(child > at_indent, "line {}: an empty list item", self.at);
                    items.push(self.node(child));
                } else {
                    items.push(scalar(&rest[2..]));
                }
            }
            Value::Array(items)
        }

        fn map(&mut self, at_indent: usize) -> Value {
            let mut map = Map::new();
            while self.at < self.lines.len() && self.next_indent() == at_indent {
                let line = self.lines[self.at];
                let rest = &line[at_indent..];
                let (key, value) = rest
                    .split_once(": ")
                    .or_else(|| rest.strip_suffix(':').map(|key| (key, "")))
                    .unwrap_or_else(|| panic!("line {}: not a key: {line}", self.at + 1));
                let key = match scalar(key) {
                    Value::String(key) => key,
                    other => other.to_string(),
                };
                self.at += 1;
                let value = match value {
                    "" => {
                        let child = self.next_indent();
                        if child > at_indent {
                            self.node(child)
                        } else {
                            Value::Null
                        }
                    }
                    "|" | "|-" => Value::String(self.block(at_indent, value == "|")),
                    other => scalar(other),
                };
                map.insert(key, value);
            }
            assert!(
                self.at >= self.lines.len() || self.next_indent() < at_indent,
                "line {}: a wrong indent",
                self.at + 1
            );
            Value::Object(map)
        }

        /// The lines of a `|` or `|-` block, with the indent of its first line removed.
        fn block(&mut self, parent: usize, keep_end: bool) -> String {
            let mut lines = Vec::new();
            while let Some(line) = self.lines.get(self.at) {
                if !line.trim().is_empty() && indent(line) <= parent {
                    break;
                }
                lines.push(*line);
                self.at += 1;
            }
            while lines.last().is_some_and(|line| line.trim().is_empty()) {
                lines.pop();
                self.at -= 1;
            }
            let width = lines.first().map_or(0, |line| indent(line));
            let text: Vec<&str> = lines.iter().map(|line| line.get(width..).unwrap_or_default()).collect();
            let mut text = text.join("\n");
            if keep_end {
                text.push('\n');
            }
            text
        }
    }

    fn scalar(text: &str) -> Value {
        match text {
            "{  }" | "{}" => json!({}),
            "[]" => json!([]),
            "null" | "~" => Value::Null,
            "true" => Value::Bool(true),
            "false" => Value::Bool(false),
            _ if text.len() >= 2 && text.starts_with('\'') && text.ends_with('\'') => {
                Value::String(text[1..text.len() - 1].replace("''", "'"))
            }
            _ if text.starts_with('"') => serde_json::from_str(text).expect("a JSON string"),
            _ => text
                .parse::<i64>()
                .map(Value::from)
                .or_else(|_| text.parse::<f64>().map(Value::from))
                .unwrap_or_else(|_| Value::String(text.to_owned())),
        }
    }
}
