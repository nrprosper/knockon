import { CanActivate, ExecutionContext, Injectable } from '@nestjs/common';
import { Reflector } from '@nestjs/core';
import { ROLES_KEY } from '../decorators/roles';

@Injectable()
export class RolesGuard implements CanActivate {
  constructor(private readonly reflector: Reflector) {}

  canActivate(context: ExecutionContext): boolean {
    const required = this.reflector.get<string[] | undefined>(ROLES_KEY, context.getHandler());
    if (!required) return true;
    const request = context.switchToHttp().getRequest<{ role?: string }>();
    return required.includes(request.role ?? '');
  }
}
