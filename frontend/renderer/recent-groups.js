const recentGroupLabels = [
    'Today', 'Yesterday', 'Earlier this week', 'Last week',
    'Earlier this month', 'Earlier this year', 'A long time ago'
];

function startOfDay(date) {
    return new Date(date.getFullYear(), date.getMonth(), date.getDate());
}

function startOfWeek(date) {
    const start = startOfDay(date);
    start.setDate(start.getDate() - (date.getDay() + 6) % 7);
    return start;
}

function recentGroup(timestamp, now) {
    const milliseconds = Number(timestamp) * 1000;
    if (!Number.isFinite(milliseconds) || milliseconds <= 0) return 'A long time ago';
    const modified = new Date(milliseconds);
    const today = startOfDay(now);
    const tomorrow = new Date(today);
    tomorrow.setDate(tomorrow.getDate() + 1);
    if (modified >= today && modified < tomorrow) return 'Today';
    const yesterday = new Date(today);
    yesterday.setDate(yesterday.getDate() - 1);
    if (modified >= yesterday && modified < today) return 'Yesterday';
    const thisWeek = startOfWeek(now);
    if (modified >= thisWeek && modified < yesterday) return 'Earlier this week';
    const lastWeek = new Date(thisWeek);
    lastWeek.setDate(lastWeek.getDate() - 7);
    if (modified >= lastWeek && modified < thisWeek) return 'Last week';
    const thisMonth = new Date(now.getFullYear(), now.getMonth(), 1);
    if (modified >= thisMonth && modified < lastWeek) return 'Earlier this month';
    const thisYear = new Date(now.getFullYear(), 0, 1);
    if (modified >= thisYear && modified < thisMonth) return 'Earlier this year';
    return 'A long time ago';
}

function groupRecentFiles(files, now = new Date()) {
    const groups = new Map(recentGroupLabels.map(label => [label, []]));
    files.forEach((file, index) => {
        groups.get(recentGroup(file.mtime, now)).push({ file, index });
    });
    return recentGroupLabels.map(label => ({
        label,
        files: groups.get(label).sort((left, right) =>
            (Number(right.file.mtime) || 0) - (Number(left.file.mtime) || 0) || left.index - right.index
        ).map(item => item.file)
    })).filter(group => group.files.length > 0);
}