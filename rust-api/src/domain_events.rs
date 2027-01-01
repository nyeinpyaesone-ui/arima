//! Versioned domain event contract registry.
//!
//! Every outbox event emitted by a domain module is named by a [`DomainEvent`]
//! variant. New emissions always use the canonical `.v1` event type; the legacy
//! unversioned names remain accepted as read-only aliases for rows already
//! persisted or replayed from dead-letter storage (alias-only compatibility:
//! both names resolve to the same contract, and there is no dual-emit).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DomainEvent {
    PeopleEmployeeCreated,
    PeopleAttendanceRecorded,
    PeopleDepartmentCreated,
    ManufacturingBomCreated,
    ManufacturingBomActivated,
    ManufacturingWorkOrderCreated,
    ManufacturingWorkOrderReleased,
    ManufacturingProductionRunRecorded,
    ManufacturingMachineStatusRecorded,
    CrmLeadCreated,
    CrmContactCreated,
    CrmOpportunityCreated,
    CrmCampaignCreated,
}

impl DomainEvent {
    #[allow(dead_code)]
    pub const ALL: [DomainEvent; 13] = [
        DomainEvent::PeopleEmployeeCreated,
        DomainEvent::PeopleAttendanceRecorded,
        DomainEvent::PeopleDepartmentCreated,
        DomainEvent::ManufacturingBomCreated,
        DomainEvent::ManufacturingBomActivated,
        DomainEvent::ManufacturingWorkOrderCreated,
        DomainEvent::ManufacturingWorkOrderReleased,
        DomainEvent::ManufacturingProductionRunRecorded,
        DomainEvent::ManufacturingMachineStatusRecorded,
        DomainEvent::CrmLeadCreated,
        DomainEvent::CrmContactCreated,
        DomainEvent::CrmOpportunityCreated,
        DomainEvent::CrmCampaignCreated,
    ];
}

#[allow(dead_code)]
pub fn canonical_event_type(event: DomainEvent) -> &'static str {
    match event {
        DomainEvent::PeopleEmployeeCreated => "people.employee.created.v1",
        DomainEvent::PeopleAttendanceRecorded => "people.attendance.recorded.v1",
        DomainEvent::PeopleDepartmentCreated => "people.department.created.v1",
        DomainEvent::ManufacturingBomCreated => "manufacturing.bom.created.v1",
        DomainEvent::ManufacturingBomActivated => "manufacturing.bom.activated.v1",
        DomainEvent::ManufacturingWorkOrderCreated => "manufacturing.work_order.created.v1",
        DomainEvent::ManufacturingWorkOrderReleased => "manufacturing.work_order.released.v1",
        DomainEvent::ManufacturingProductionRunRecorded => {
            "manufacturing.production_run.recorded.v1"
        }
        DomainEvent::ManufacturingMachineStatusRecorded => {
            "manufacturing.machine_status.recorded.v1"
        }
        DomainEvent::CrmLeadCreated => "crm.lead.created.v1",
        DomainEvent::CrmContactCreated => "crm.contact.created.v1",
        DomainEvent::CrmOpportunityCreated => "crm.opportunity.created.v1",
        DomainEvent::CrmCampaignCreated => "crm.campaign.created.v1",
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
        "people.department.created.v1" | "people.department.created" => {
            Some(DomainEvent::PeopleDepartmentCreated)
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
        "manufacturing.production_run.recorded.v1" | "manufacturing.production_run.recorded" => {
            Some(DomainEvent::ManufacturingProductionRunRecorded)
        }
        "manufacturing.machine_status.recorded.v1" | "manufacturing.machine_status.recorded" => {
            Some(DomainEvent::ManufacturingMachineStatusRecorded)
        }
        "crm.lead.created.v1" | "crm.lead.created" => Some(DomainEvent::CrmLeadCreated),
        "crm.contact.created.v1" | "crm.contact.created" => Some(DomainEvent::CrmContactCreated),
        "crm.opportunity.created.v1" | "crm.opportunity.created" => {
            Some(DomainEvent::CrmOpportunityCreated)
        }
        "crm.campaign.created.v1" | "crm.campaign.created" => Some(DomainEvent::CrmCampaignCreated),
        _ => None,
    }
}

#[allow(dead_code)]
pub fn aggregate_type(event: DomainEvent) -> &'static str {
    match event {
        DomainEvent::PeopleEmployeeCreated => "employee",
        DomainEvent::PeopleAttendanceRecorded => "attendance_entry",
        DomainEvent::PeopleDepartmentCreated => "department",
        DomainEvent::ManufacturingBomCreated | DomainEvent::ManufacturingBomActivated => {
            "bill_of_material"
        }
        DomainEvent::ManufacturingWorkOrderCreated
        | DomainEvent::ManufacturingWorkOrderReleased => "work_order",
        DomainEvent::ManufacturingProductionRunRecorded => "production_run",
        DomainEvent::ManufacturingMachineStatusRecorded => "machine_status_event",
        DomainEvent::CrmLeadCreated => "crm_lead",
        DomainEvent::CrmContactCreated => "crm_contact",
        DomainEvent::CrmOpportunityCreated => "crm_opportunity",
        DomainEvent::CrmCampaignCreated => "crm_campaign",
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
        assert_eq!(canonical.len(), 13);
        assert_eq!(canonical.iter().collect::<HashSet<_>>().len(), 13);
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
                "people.department.created",
                DomainEvent::PeopleDepartmentCreated,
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
            (
                "manufacturing.production_run.recorded",
                DomainEvent::ManufacturingProductionRunRecorded,
            ),
            (
                "manufacturing.machine_status.recorded",
                DomainEvent::ManufacturingMachineStatusRecorded,
            ),
            ("crm.lead.created", DomainEvent::CrmLeadCreated),
            ("crm.contact.created", DomainEvent::CrmContactCreated),
            (
                "crm.opportunity.created",
                DomainEvent::CrmOpportunityCreated,
            ),
            ("crm.campaign.created", DomainEvent::CrmCampaignCreated),
        ];
        assert_eq!(aliases.len(), DomainEvent::ALL.len());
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
