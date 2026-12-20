import { assertSessionIdentityUpdate } from "../session-binding-guard.js";
import { bindNewSession } from "../runtime-connection.js";
import { MemberRouter } from "./member-router.js";
import { randomUUID } from "node:crypto";
import type { ProjectRun, Session, TeamDefinition, TeamMember } from "@agenthub/domain";
import { Database } from "../../database/index.js";
import { CoreError } from "../../errors.js";

export class SessionRouter {
  constructor(private readonly database: Database) {}

  main(projectRun: ProjectRun, team: TeamDefinition, existingSessionId?: string): Session {
    if (existingSessionId) {
      const existing = this.database.sessions.get(existingSessionId);
      if (existing && existing.projectId === projectRun.projectId) {
        const updated = { ...existing, teamId: team.id, projectRunId: projectRun.id, memberId: projectRun.mainMemberId, agentInstanceId: projectRun.mainAgentInstanceId, updatedAt: new Date().toISOString() };
        assertSessionIdentityUpdate(existing, updated, this.database);
        this.database.sessions.save(updated);
        return updated;
      }
    }
    const member = team.members?.find((item) => item.id === projectRun.mainMemberId);
    return this.create(projectRun, projectRun.mainMemberId, `Run: ${projectRun.goal.slice(0, 80)}`, {
      teamId: team.id, agentInstanceId: projectRun.mainAgentInstanceId,
      connectionId: member?.connectionId, connectionRevision: member?.connectionRevision,
      model: member?.model, reasoningEffort: member?.reasoningEffort, serviceTier: member?.serviceTier, permissionMode: member?.permissionMode
    });
  }

  delegated(projectRun: ProjectRun, team: TeamDefinition, member: TeamMember, parent: Session, taskId: string, title: string, targetSessionId?: string): Session {
    const connectionId = member.connectionId ?? parent.connectionId;
    const connectionRevision = member.connectionId ? member.connectionRevision : parent.connectionRevision;
    const assertBinding = (session: Session): void => {
      if (session.connectionId !== connectionId || (connectionRevision !== undefined && session.connectionRevision !== connectionRevision)
        || (session.agentInstanceId && session.agentInstanceId !== member.agentInstanceId)) {
        throw new CoreError("IPC_INVALID_REQUEST", { field: "connectionId", reason: "This delegated session uses a different harness or account; create a new delegated session" });
      }
    };
    if (targetSessionId) {
      const target = this.database.sessions.get(targetSessionId);
      if (
        !target ||
        target.projectId !== projectRun.projectId ||
        target.teamId !== team.id ||
        target.memberId !== member.id ||
        target.parentSessionId !== parent.id ||
        target.id === parent.id
      ) {
        throw new CoreError("PLAN_SCHEMA_INVALID", { reason: "invalid_continue_session", targetSessionId, memberId: member.id });
      }
      assertBinding(target);
      const continued: Session = {
        ...target,
        projectRunId: projectRun.id,
        parentSessionId: parent.id,
        taskId,
        permissionMode: member.permissionMode,
        status: "idle",
        updatedAt: new Date().toISOString()
      };
      this.database.sessions.save(continued);
      return continued;
    }
    const existing = this.database.sessions.list(projectRun.projectId, member.id)
      .find((session) => session.projectRunId === projectRun.id && session.taskId === taskId);
    if (existing) { assertBinding(existing); return existing; }
    return this.create(projectRun, member.id, title, {
      teamId: team.id,
      parentSessionId: parent.id,
      connectionId,
      connectionRevision,
      agentInstanceId: member.agentInstanceId,
      taskId,
      permissionMode: member.permissionMode,
      model: member.model,
      reasoningEffort: member.reasoningEffort,
      serviceTier: member.serviceTier
    });
  }

  replacementMain(projectRun: ProjectRun, team: TeamDefinition, memberId: string, previous: Session): Session {
    const member = team.members.find((candidate) => candidate.id === memberId);
    return this.create(projectRun, memberId, `Recovery: ${projectRun.goal.slice(0, 80)}`, {
      teamId: team.id,
      parentSessionId: previous.id,
      connectionId: member?.connectionId ?? previous.connectionId,
      connectionRevision: member?.connectionId ? member.connectionRevision : previous.connectionRevision,
      agentInstanceId: member?.agentInstanceId,
      permissionMode: member?.permissionMode,
      model: member?.model,
      reasoningEffort: member?.reasoningEffort,
      serviceTier: member?.serviceTier
    });
  }

  private create(
    projectRun: ProjectRun,
    memberId: string,
    title: string,
    context: Pick<Session, "teamId" | "parentSessionId" | "taskId" | "agentInstanceId" | "model" | "reasoningEffort" | "serviceTier" | "connectionId" | "connectionRevision" | "permissionMode"> = { teamId: projectRun.teamId }
  ): Session {
    const now = new Date().toISOString();
    let session: Session = {
      id: randomUUID(),
      projectId: projectRun.projectId,
      projectRunId: projectRun.id,
      teamId: context.teamId ?? projectRun.teamId,
      parentSessionId: context.parentSessionId,
      taskId: context.taskId,
      agentInstanceId: context.agentInstanceId,
      connectionId: context.connectionId,
      connectionRevision: context.connectionRevision,
      model: context.model,
      reasoningEffort: context.reasoningEffort,
      serviceTier: context.serviceTier,
      permissionMode: context.permissionMode,
      memberId,
      title,
      status: "idle",
      unreadCount: 0,
      createdAt: now,
      updatedAt: now
    };
    if (session.connectionId) session = bindNewSession(this.database, session, new MemberRouter(this.database).resolveSession(session));
    this.database.sessions.save(session);
    return session;
  }
}
