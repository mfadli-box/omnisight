export const groups = [
  ["Core Governance", "cm", [["CM01","Identity","identity"],["CM02","Tenant Data","tenant-data"],["CM03","Audit Trail","audit-trail"]]],
  ["Container Engine", "ct", [["CT01","Stacks","stacks"],["CT02","Terminal / Logs","images"]]],
  ["Monitoring & Telemetry", "mn", [["MN01","Agent Metrics","agent-metrics"],["MN02","Uptime & SSL","uptime"],["MN03","SNMP","snmp-topology"],["MN04","Alerting","alerts"]]],
  ["SecOps & Access Guard", "se", [["SE01","Vault PAM","pam-vault"],["SE01","Terminal Bastion","pam-terminal"],["SE02","SIEM & WAF","threat-guard"]]],
  ["Network & Proxy", "np", [["NP01","Nginx Manager","proxy-manager"],["NP02","IPAM Source of Truth","ipam"]]],
  ["Asset & CMDB", "am", [["AM01","IT Asset Inventory","hardware"],["AM02","DCIM 42U Rack","dcim-racks"],["AM03","Store CMDB","store-assets"]]],
  ["ServiceDesk", "sd", [["SD01","Incident Tickets","tickets"],["SD02","SLA Escalation","sla-monitor"]]],
  ["AI Gateway", "ag", [["AG01","MCP Router","mcp-registry"],["AG02","Directus Work Log","work-log"]]],
] as const;
