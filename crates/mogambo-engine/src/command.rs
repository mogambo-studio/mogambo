use serde::{Deserialize, Serialize};

/// One action on a document.
///
/// Commands are plain data. On the wire each is a JSON object whose `op`
/// field names the operation, for example
/// `{"op": "point.create", "id": "a", "at": [0, 0, 0]}`. Unknown fields are
/// rejected rather than ignored, so a misspelt field is an error and not a
/// silent default.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", deny_unknown_fields)]
pub enum Command {
    /// Creates a point.
    #[serde(rename = "point.create")]
    PointCreate {
        /// Identifier for the new point. If omitted, the engine assigns the
        /// next free `point-N`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        /// Position as `[x, y, z]`.
        at: [f64; 3],
    },

    /// Moves existing entities by a rigid transform.
    #[serde(rename = "entity.transform")]
    EntityTransform {
        /// Identifiers of the entities to move.
        targets: Vec<String>,
        /// The motion to apply.
        transform: TransformSpec,
    },

    /// Measures the distance between two points. Does not change the document.
    #[serde(rename = "measure.distance")]
    MeasureDistance {
        /// Identifier of the first point.
        from: String,
        /// Identifier of the second point.
        to: String,
    },

    /// Opens a transaction. Transactions nest.
    #[serde(rename = "tx.begin")]
    TxBegin {},

    /// Keeps every change made since the matching `tx.begin`.
    #[serde(rename = "tx.commit")]
    TxCommit {},

    /// Discards every change made since the matching `tx.begin`.
    #[serde(rename = "tx.rollback")]
    TxRollback {},
}

/// A rigid motion, as written in a command.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum TransformSpec {
    /// Moves by a displacement.
    Translate {
        /// Displacement as `[x, y, z]`.
        by: [f64; 3],
    },
    /// Rotates about an axis line.
    Rotate {
        /// Direction of the axis. Any non-zero length is accepted.
        axis: [f64; 3],
        /// Angle in degrees, counter-clockwise when looking against the axis.
        angle_deg: f64,
        /// A point on the axis line. Defaults to the origin.
        #[serde(default)]
        about: [f64; 3],
    },
}

/// What a successful command produced.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Outcome {
    /// A point was created.
    PointCreated {
        /// Identifier of the new point.
        id: String,
    },
    /// Entities were moved.
    Transformed {
        /// Identifiers of the entities that moved, in the order given.
        transformed: Vec<String>,
    },
    /// A distance was measured.
    Distance {
        /// The distance.
        distance: f64,
    },
    /// The command succeeded and has nothing to report.
    Done {},
}
