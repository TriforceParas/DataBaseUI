export type FilterOperator =
    | 'equals'
    | 'not_equals'
    | 'contains'
    | 'not_contains'
    | 'starts_with'
    | 'ends_with'
    | 'greater_than'
    | 'less_than'
    | 'greater_than_or_equal'
    | 'less_than_or_equal'
    | 'is_null'
    | 'is_not_null'
    | 'between'
    | 'in_list'
    | 'not_in_list'
    | 'date_on'
    | 'date_before'
    | 'date_after'
    | 'json_path_equals';

export interface FilterCondition {
    id: string;
    enabled: boolean;
    column: string;
    operator: FilterOperator;
    value: string;
    value2: string;
    path: string;
}

export interface FilterGroup {
    version: 2;
    id: string;
    enabled: boolean;
    combinator: 'and' | 'or';
    children: FilterNode[];
}

export type FilterNode = { kind: 'condition'; value: FilterCondition } | { kind: 'group'; value: FilterGroup };
