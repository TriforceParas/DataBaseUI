import { type FilterGroup } from '../../types';

export const emptyFilterGroup = (): FilterGroup => ({
    version: 2,
    id: crypto.randomUUID(),
    enabled: true,
    combinator: 'and',
    children: [],
});

export const countEnabledConditions = (group: FilterGroup): number =>
    group.enabled
        ? group.children.reduce(
              (count, node) =>
                  count +
                  (node.kind === 'condition'
                      ? Number(node.value.enabled && Boolean(node.value.column))
                      : countEnabledConditions(node.value)),
              0
          )
        : 0;

export const filterPredicatePreview = (group: FilterGroup): string => {
    let parameter = 0;
    const render = (current: FilterGroup): string => {
        if (!current.enabled) return '';
        const clauses = current.children
            .map((node) => {
                if (node.kind === 'group') return render(node.value);
                const item = node.value;
                if (!item.enabled || !item.column) return '';
                const column = `«${item.column}»`;
                const next = () => `$${++parameter}`;
                switch (item.operator) {
                    case 'is_null':
                        return `${column} IS NULL`;
                    case 'is_not_null':
                        return `${column} IS NOT NULL`;
                    case 'between':
                        return `${column} BETWEEN ${next()} AND ${next()}`;
                    case 'in_list':
                    case 'not_in_list': {
                        const size = Math.max(1, item.value.split(',').filter(Boolean).length);
                        const operator = item.operator === 'not_in_list' ? 'NOT IN' : 'IN';
                        return `${column} ${operator} (${Array.from({ length: size }, next).join(', ')})`;
                    }
                    case 'json_path_equals':
                        return `JSON_PATH(${column}, ${next()}) = ${next()}`;
                    default:
                        return `${column} ${item.operator.replace(/_/g, ' ').toUpperCase()} ${next()}`;
                }
            })
            .filter(Boolean);
        const combinator = current.combinator === 'or' ? ' OR ' : ' AND ';
        return clauses.length ? `(${clauses.join(combinator)})` : '';
    };
    return render(group) || '(no active predicate)';
};
