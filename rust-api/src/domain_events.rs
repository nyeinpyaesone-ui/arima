#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum DomainEvent {
    PeopleEmployeeCreated,
    PeopleAttendanceRecorded,
    ManufacturingBomCreated,
    ManufacturingBomActivated,
    ManufacturingWorkOrderCreated,
    ManufacturingWorkOrderReleased,
}

#[allow(dead_code)]
impl DomainEvent {
    pub const ALL: [DomainEvent; 6] = [
        DomainEvent::PeopleEmployeeCreated,
        DomainEvent::PeopleAttendanceRecorded,
        DomainEvent::ManufacturingBomCreated,
        DomainEvent::ManufacturingBomActivated,
        DomainEvent::ManufacturingWorkOrderCreated,
        DomainEvent::ManufacturingWorkOrderReleased,
    ];
}

#[allow(dead_code)]
pub fn canonical_event_type(event: DomainEvent) -> &'static str {
    match event {
        DomainEvent::PeopleEmployeeCreated => "people.employee.created.v1",
        DomainEvent::PeopleAttendanceRecorded => "people.attendance.recorded.v1",
        DomainEvent::ManufacturingBomCreated => "manufacturing.bom.created.v1",
        DomainEvent::ManufacturingBomActivated => "manufacturing.bom.activated.v1",
        DomainEvent::ManufacturingWorkOrderCreated => "manufacturing.work_order.created.v1",
        DomainEvent::ManufacturingWorkOrderReleased => "manufacturing.work_order.released.v1",
    }
}

#[allow(dead_code)]
pub fn resolve_event_type(name: &str) -> Option<DomainEvent> {
    match name {
        "people.employee.created.v1" | "people.employee.created" => {
            Some(DomainEvent::PeopleEmployeeCreated)
        }
        "people.attendance.recorded.v1" | "people.attendance.recorded" => {
            Some(DomainEvent::PeopleAttendanceRecorded)
        }
        "manufacturing.bom.created.v1" | "manufacturing.bom.created" => {
            Some(DomainEvent::ManufacturingBomCreated)
        }
        "manufacturing.bom.activated.v1" | "manufacturing.bom.activated" => {
            Some(DomainEvent::ManufacturingBomActivated)
        }
        "manufacturing.work_order.created.v1" | "manufacturing.work_order.created" => {
            Some(DomainEvent::ManufacturingWorkOrderCreated)
        }
        "manufacturing.work_order.released.v1" | "manufacturing.work_order.released" => {
            Some(DomainEvent::ManufacturingWorkOrderReleased)
        }
        _ => None,
    }
}

#[allow(dead_code)]
pub fn aggregate_type(event: DomainEvent) -> &'static str {
    match event {
        DomainEvent::PeopleEmployeeCreated => "employee",
        DomainEvent::PeopleAttendanceRecorded => "attendance_entry",
        DomainEvent::ManufacturingBomCreated | DomainEvent::ManufacturingBomActivated => {
            "bill_of_material"
        }
        DomainEvent::ManufacturingWorkOrderCreated
        | DomainEvent::ManufacturingWorkOrderReleased => "work_order",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn all_event_names_and_aliases_are_unique() {
        let all = DomainEvent::ALL;
        let canonical: Vec<_> = all.iter().map(|e| canonical_event_type(*e)).collect();
        assert_eq!(canonical.len(), 6);
        assert_eq!(canonical.iter().collect::<HashSet<_>>().len(), 6);
        for event in all {
            assert!(canonical_event_type(event).ends_with(".v1"));
            assert_eq!(resolve_event_type(canonical_event_type(event)), Some(event));
        }
    }

    #[test]
    fn legacy_event_type_aliases_to_v1_contract() {
        let aliases = [
            (
                "people.employee.created",
                DomainEvent::PeopleEmployeeCreated,
            ),
            (
                "people.attendance.recorded",
                DomainEvent::PeopleAttendanceRecorded,
            ),
            (
                "manufacturing.bom.created",
                DomainEvent::ManufacturingBomCreated,
            ),
            (
                "manufacturing.bom.activated",
                DomainEvent::ManufacturingBomActivated,
            ),
            (
                "manufacturing.work_order.created",
                DomainEvent::ManufacturingWorkOrderCreated,
            ),
            (
                "manufacturing.work_order.released",
                DomainEvent::ManufacturingWorkOrderReleased,
            ),
        ];
        for (legacy, expected) in aliases {
            assert_eq!(resolve_event_type(legacy), Some(expected));
            assert_eq!(canonical_event_type(expected), format!("{legacy}.v1"));
        }
    }

    #[test]
    fn unknown_event_type_is_not_resolved() {
        assert_eq!(resolve_event_type("people.employee.created.v2"), None);
        assert_eq!(resolve_event_type(""), None);
    }
}
