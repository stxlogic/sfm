const typeGroups = ['Folders', 'Images', 'Audio', 'Video', 'Documents', 'Archives', 'Applications', 'Other'];
const sizeGroups = ['Folders', 'Tiny', 'Small', 'Medium', 'Large', 'Unknown Size'];
const mib = 1024 * 1024;

function typeGroup(file) {
    if (file.isDirectory || file.isDir || file.contentType === 'inode/directory') return 'Folders';
    const contentType = String(file.contentType || '').toLowerCase();
    if (contentType.startsWith('image/')) return 'Images';
    if (contentType.startsWith('audio/')) return 'Audio';
    if (contentType.startsWith('video/')) return 'Video';
    if (contentType.startsWith('text/') || /pdf|msword|word|document|spreadsheet|ms-excel|presentation|powerpoint|opendocument|json|xml/.test(contentType)) return 'Documents';
    if (/zip|tar|gzip|compressed|archive|rar/.test(contentType)) return 'Archives';
    if (contentType.startsWith('application/') && contentType !== 'application/octet-stream') return 'Applications';
    return 'Other';
}

function sizeGroup(file) {
    if (file.isDirectory || file.isDir || file.contentType === 'inode/directory') return 'Folders';
    if (file.size === undefined || file.size === null || file.size === '') return 'Unknown Size';
    const size = Number(file.size);
    if (!Number.isFinite(size) || size < 0) return 'Unknown Size';
    if (size < mib) return 'Tiny';
    if (size < 16 * mib) return 'Small';
    if (size < 128 * mib) return 'Medium';
    return 'Large';
}

function groupFiles(files, groupBy) {
    if (groupBy === 'Date Modified') return groupRecentFiles(files);
    const labels = groupBy === 'Type' ? typeGroups : groupBy === 'Size' ? sizeGroups : null;
    if (!labels) return null;
    const grouped = new Map(labels.map(label => [label, []]));
    files.forEach(file => grouped.get(groupBy === 'Type' ? typeGroup(file) : sizeGroup(file)).push(file));
    return labels.map(label => ({ label, files: grouped.get(label) })).filter(group => group.files.length > 0);
}
